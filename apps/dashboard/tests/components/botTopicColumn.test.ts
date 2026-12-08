import { page } from "$app/state";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { navigate } from "$lib/navigation";
import type { Bot, BotTopicSummary } from "../../src/api/types";
import BotTopicColumn from "../../src/components/bots/BotTopicColumn.svelte";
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
  no_reply_message_id: null,
  root_message_id: null,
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
  await fireEvent.click(dialog.getByRole("button", { name: "Create and open" }));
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
  expect(create).toHaveBeenCalledWith("design", { title: "Design review" });
});

test("shows only groups with open topics and switches to the column empty state after the last one closes", async () => {
  vi.mocked(testDevice.api.listBots).mockResolvedValue([
    bot,
    { ...bot, bot_id: "docs", name: "Docs" },
  ]);
  const list = vi.spyOn(testDevice.api, "listBotTopics").mockImplementation(async (id, filter) => ({
    topics: id === "design" && filter === "open" ? [topic] : [],
    next_before: null,
  }));
  render(BotTopicColumn);
  const column = within(screen.getByRole("navigation", { name: "Global topic column" }));
  await column.findByRole("link", { name: /Design review/ });
  expect(column.getByRole("link", { name: "Design" })).toBeVisible();
  expect(column.queryByRole("link", { name: "Docs" })).toBeNull();
  expect(column.getByRole("link", { name: "All topics" })).toHaveAttribute(
    "href",
    expect.stringContaining("/bots/design?view=topics"),
  );
  expect(column.queryByRole("status")).toBeNull();

  list.mockResolvedValue({ topics: [], next_before: null });
  await testDevice.queryClient.invalidateQueries({ queryKey: ["bot-topics", "design", "list"] });
  expect(await column.findByRole("status")).toHaveTextContent(/\S/);
  expect(column.queryAllByRole("link")).toHaveLength(0);
});
