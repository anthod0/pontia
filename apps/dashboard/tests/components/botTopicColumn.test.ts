import { page } from "$app/state";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { navigate } from "$lib/navigation";
import type { Bot, BotTopicListPage, BotTopicSummary } from "../../src/api/types";
import BotTopicColumn from "../../src/components/bots/BotTopicColumn.svelte";
import { DeviceRuntime } from "../../src/device/runtime";
import { testDevice } from "../deviceFixture";

vi.mock("../../src/features/bots/topicColumn.svelte", () => ({
  useTopicColumn: () => ({ setDetached: vi.fn() }),
}));
vi.mock("$lib/navigation", async (importOriginal) => ({
  ...(await importOriginal()),
  navigate: vi.fn(),
}));

const bot: Bot = {
  bot_id: "design",
  name: "Design",
  description: null,
  avatar_shape: "classic",
  avatar_color: "blue",
  client_type: "pi",
  client_key: "default",
  model: "test",
  reasoning_effort: null,
};
const topic: BotTopicSummary = {
  id: "review",
  title: "Design review",
  bot_id: "design",
  color: "blue",
  status: "open",
  work_status: { kind: "idle" },
  pinned: false,
  archived_at: null,
  created_at: "2026-05-14T00:00:00Z",
  last_activity_at: "2026-05-14T00:00:00Z",
  message_count: 0,
  reply_count: 0,
  open_todo_count: 0,
  root_message_id: null,
  summary: null,
  summary_updated_at: null,
  root_summary: null,
  latest_reply: null,
};

beforeEach(() => {
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue([]);
});
afterEach(() => vi.restoreAllMocks());

test("disables topic creation when the route has no Bot", () => {
  render(BotTopicColumn);
  expect(screen.getByRole("button", { name: "Create topic" })).toBeDisabled();
});

test("opens all topics for the current device and Bot", async () => {
  vi.spyOn(page, "params", "get").mockReturnValue({ handle: "work", botId: "design" });
  render(BotTopicColumn, { handle: "work" });
  await fireEvent.click(screen.getByRole("button", { name: "All topics" }));
  expect(navigate).toHaveBeenCalledWith(
    "/bots/design",
    { view: "topics" },
    { scope: "/work", preserveSidePanel: true },
  );
});

test("creates a topic for the route Bot and opens it within the current device", async () => {
  vi.spyOn(page, "params", "get").mockReturnValue({ handle: "work", botId: "design" });
  const create = vi.spyOn(testDevice.api, "createBotTopic").mockResolvedValue({
    topic,
    imported_count: 0,
  });
  render(BotTopicColumn, { handle: "work" });
  await fireEvent.click(screen.getByRole("button", { name: "Create topic" }));
  const dialog = within(await screen.findByRole("dialog", { name: "New topic" }));
  await fireEvent.input(dialog.getByRole("textbox", { name: "Topic title" }), {
    target: { value: "Design review" },
  });
  await fireEvent.click(dialog.getByRole("button", { name: "Create" }));
  await waitFor(() =>
    expect(navigate).toHaveBeenCalledWith(
      "/bots/design",
      { topic: "review" },
      {
        scope: "/work",
        preserveSidePanel: true,
      },
    ),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(create).toHaveBeenCalledWith("design", { title: "Design review" });
});

test("merges pages across Bots by pin and activity, with the owning avatar and link on each row", async () => {
  const docs = { ...bot, bot_id: "docs", name: "Docs", avatar_color: "green" } as const;
  vi.mocked(testDevice.api.listBots).mockResolvedValue([bot, docs]);
  const newest = {
    ...topic,
    id: "latest",
    open_todo_count: 2,
    last_activity_at: "2026-05-16T00:00:00Z",
  };
  const middle = {
    ...topic,
    id: "guide",
    bot_id: docs.bot_id,
    last_activity_at: "2026-05-15T00:00:00Z",
  };
  const pinned = {
    ...middle,
    id: "pinned",
    open_todo_count: 3,
    work_status: { kind: "processing" } as const,
    pinned: true,
    last_activity_at: "2026-05-01T00:00:00Z",
  };
  vi.spyOn(testDevice.api, "listBotTopics").mockImplementation(async (id, filter, before) => {
    expect(filter).toBe("open");
    if (id === docs.bot_id) return { topics: [pinned, middle], next_before: null };
    return before
      ? { topics: [topic], next_before: null }
      : { topics: [newest], next_before: "older" };
  });
  render(BotTopicColumn, { handle: "work" });
  const column = within(screen.getByRole("navigation", { name: "Global topic column" }));
  await waitFor(() => expect(column.getAllByRole("link")).toHaveLength(4));
  const links = column.getAllByRole("link");
  expect(links.map((link) => link.getAttribute("href"))).toEqual([
    "/work/bots/docs?topic=pinned",
    "/work/bots/design?topic=latest",
    "/work/bots/docs?topic=guide",
    "/work/bots/design?topic=review",
  ]);
  for (const [i, name] of ["Docs", "Design", "Docs", "Design"].entries()) {
    expect(within(links[i]).getByRole("img", { name }).querySelector("svg")).toBeVisible();
  }
  expect(links[0].querySelector("svg.bot")).not.toHaveClass("idle");
  expect(links[0].querySelector('span[class*="size-[7px]"]')).toBeNull();
  expect(within(links[0]).queryByLabelText(/open todos/)).toBeNull();
  expect(links[1].querySelector("svg.bot")).toHaveClass("idle");
  expect(within(links[1]).getByRole("img", { name: "2 open todos" })).toBeEmptyDOMElement();
  await fireEvent.click(links[2]);
  expect(navigate).toHaveBeenCalledWith(
    "/bots/docs",
    { topic: "guide" },
    { scope: "/work", preserveSidePanel: true },
  );
});

test("replaces the column loading state as soon as one Bot has topics", async () => {
  const design = Promise.withResolvers<BotTopicListPage>();
  const docs = Promise.withResolvers<BotTopicListPage>();
  vi.mocked(testDevice.api.listBots).mockResolvedValue([bot, { ...bot, bot_id: "docs" }]);
  vi.spyOn(testDevice.api, "listBotTopics").mockImplementation((id) =>
    id === bot.bot_id ? design.promise : docs.promise,
  );
  render(BotTopicColumn);
  const column = within(screen.getByRole("navigation", { name: "Global topic column" }));
  await column.findByRole("status", { name: "Loading topics…" });
  design.resolve({ topics: [topic], next_before: null });
  await column.findByRole("link", { name: /Design review/ });
  expect(column.queryByRole("status")).toBeNull();
  docs.resolve({ topics: [], next_before: null });
});

test("shows the empty state when the last open topic closes", async () => {
  vi.mocked(testDevice.api.listBots).mockResolvedValue([bot, { ...bot, bot_id: "docs" }]);
  const list = vi.spyOn(testDevice.api, "listBotTopics").mockImplementation(async (id) => ({
    topics: id === "design" ? [topic] : [],
    next_before: null,
  }));
  render(BotTopicColumn);
  const column = within(screen.getByRole("navigation", { name: "Global topic column" }));
  await column.findByRole("link", { name: /Design review/ });
  expect(column.queryByRole("status")).toBeNull();

  list.mockResolvedValue({ topics: [], next_before: null });
  await testDevice.queryClient.invalidateQueries({ queryKey: ["bot-topics", "design", "list"] });
  expect(await column.findByRole("status")).toHaveTextContent(/\S/);
  expect(column.queryAllByRole("link")).toHaveLength(0);
});

test("opens an identically named topic on its owning device and omits offline topics", async ({
  onTestFinished,
}) => {
  const laptopRuntime = new DeviceRuntime("laptop", testDevice.access);
  onTestFinished(() => laptopRuntime.dispose());
  vi.spyOn(laptopRuntime.api, "listBots").mockResolvedValue([bot]);
  vi.spyOn(laptopRuntime.api, "listBotTopics").mockResolvedValue({
    topics: [{ ...topic, id: "laptop-review" }],
    next_before: null,
  });
  const online = {
    id: "studio",
    handle: "studio",
    name: "Studio",
    state: "online" as const,
    runtime: testDevice,
  };
  const laptop = {
    ...online,
    id: "laptop",
    handle: "laptop",
    name: "Laptop",
    runtime: laptopRuntime,
  };
  const nas = {
    ...online,
    id: "nas-box",
    handle: "nas-box",
    name: "NAS",
    state: "offline" as const,
  };
  vi.spyOn(page, "params", "get").mockReturnValue({ handle: "studio", botId: bot.bot_id });
  vi.mocked(testDevice.api.listBots).mockResolvedValue([bot]);
  vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue({
    topics: [topic],
    next_before: null,
  });
  render(BotTopicColumn, { handle: "studio", devices: [online, laptop, nas] });
  const first = await within(screen.getByRole("region", { name: "Studio" })).findByRole("link");
  const second = await within(screen.getByRole("region", { name: "Laptop" })).findByRole("link");
  expect(within(screen.getByRole("region", { name: "NAS" })).queryByRole("link")).toBeNull();
  first.focus();
  await fireEvent.keyDown(first, { key: "ArrowDown" });
  expect(second).toHaveFocus();
  await fireEvent.click(second);
  expect(navigate).toHaveBeenCalledWith(
    "/bots/design",
    { topic: "laptop-review" },
    { scope: "/laptop", preserveSidePanel: true },
  );
});
