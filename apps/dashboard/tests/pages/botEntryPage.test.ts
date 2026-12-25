import Toaster from "../../src/lib/components/ui/sonner/sonner.svelte";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import BotEntryPage from "../../src/pages/BotEntryPage.svelte";
import BotsPage from "../../src/routes/[[handle=handle]]/bots/+page.svelte";
import type { Bot } from "../../src/api/types";

const goto = vi.hoisted(() => vi.fn(async () => {}));
vi.mock("$app/navigation", () => ({ goto }));

const first: Bot = {
  bot_id: "first",
  name: "Pontia",
  description: null,
  avatar_shape: "classic",
  avatar_color: "blue",
  client_type: "pi",
  client_key: "default",
  model: "provider/model",
  reasoning_effort: null,
};

beforeEach(() => {
  goto.mockClear();
  window.history.replaceState({}, "", "/dashboard/bot");
  vi.spyOn(testDevice.api, "listBotClients").mockResolvedValue([
    { id: "pi", name: "Pi", client_type: "pi", client_key: "default" },
  ]);
  vi.spyOn(testDevice.api, "listAgentClientModels").mockResolvedValue({
    models: [{ id: "provider/model", name: "Test model", description: "provider" }],
    version: null,
    fetched_at: Date.now(),
    default_model: null,
  });
});
afterEach(() => vi.restoreAllMocks());

test("opens the first existing Bot without creating one", async () => {
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue([first, { ...first, bot_id: "second" }]);
  const save = vi.spyOn(testDevice.api, "saveBot");
  render(BotEntryPage);
  await waitFor(() =>
    expect(goto).toHaveBeenCalledWith("/dashboard/bots/first", { replaceState: true }),
  );
  expect(save).not.toHaveBeenCalled();
});

test("shows the Bot chat skeleton while the Bot list loads", () => {
  vi.spyOn(testDevice.api, "listBots").mockReturnValue(new Promise(() => {}));
  render(BotEntryPage);
  const skeleton = screen.getByRole("status", { name: "Loading conversation" });
  expect(skeleton).toHaveAttribute("data-bot-conversation-skeleton");
});

test("creates the first Bot from client and model and opens it on the selected device", async () => {
  render(Toaster);
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue([]);
  const save = vi
    .spyOn(testDevice.api, "saveBot")
    .mockRejectedValueOnce(new Error("Offline"))
    .mockResolvedValue(first);
  render(BotEntryPage, { routeScope: "/office-mac" });
  await fireEvent.click(await screen.findByRole("radio", { name: "Mochi" }));
  await fireEvent.click(screen.getByRole("radio", { name: "Rose" }));
  await waitFor(() => expect(screen.getByLabelText("Model")).toBeEnabled());
  await fireEvent.click(screen.getByLabelText("Model"));
  await fireEvent.click(await screen.findByLabelText("Test model"));
  const submit = screen.getByRole("button", { name: "Start chatting" });
  await waitFor(() => expect(submit).toBeEnabled());
  await fireEvent.click(submit);
  await screen.findByRole("alert");
  expect(goto).not.toHaveBeenCalled();
  await fireEvent.click(submit);
  await waitFor(() =>
    expect(goto).toHaveBeenCalledWith("/office-mac/bots/first", { replaceState: true }),
  );
  expect(save).toHaveBeenLastCalledWith(
    {
      name: "Pontia",
      description: null,
      client_type: "pi",
      client_key: "default",
      model: "provider/model",
      reasoning_effort: null,
      avatar_shape: "mochi",
      avatar_color: "rose",
    },
    undefined,
    "en",
  );
});

test("retries a failed Bot list before deciding whether to show setup", async () => {
  render(Toaster);
  vi.spyOn(testDevice.api, "listBots")
    .mockRejectedValueOnce(new Error("Offline"))
    .mockResolvedValue([first]);
  testDevice.queryClient.setQueryDefaults(["bots"], { retry: false });
  render(BotEntryPage);
  const retry = await screen.findByRole("button", { name: "Retry" });
  expect(screen.queryByLabelText("Model")).not.toBeInTheDocument();
  await fireEvent.click(retry);
  await waitFor(() =>
    expect(goto).toHaveBeenCalledWith("/dashboard/bots/first", { replaceState: true }),
  );
});

test.each([undefined, "/office-mac"])(
  "opens workspace setup in the same device scope: %s",
  async (routeScope) => {
    vi.spyOn(testDevice.api, "listBots").mockResolvedValue([]);
    render(BotEntryPage, { routeScope });
    const link = await screen.findByRole("link", {
      name: "Set up a workspace and start a Session",
    });
    const target = `${routeScope ?? "/dashboard"}/chat`;
    expect(link).toHaveAttribute("href", target);
    await fireEvent.click(link);
    await waitFor(() => expect(goto).toHaveBeenCalledWith(target, {}));
  },
);

test("the desktop directory filters paginated topics, omits work and todo indicators and opens the selected topic", async () => {
  window.history.replaceState({}, "", "/dashboard/bots");
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue([first]);
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot: first,
    entries: [],
    status: { kind: "working", title: "Background work" },
    open_todo_count: 19,
    main_open_todo_count: 19,
    next_before: null,
    generation_notice: null,
    notice_session_id: null,
    file_link_session: null,
  });
  const topics = ["Pinned item", "Second", "Third", "Release notes", "Old discussion"].map(
    (title, i) =>
      ({
        id: "topic" + i,
        title,
        bot_id: first.bot_id,
        color: "blue",
        pinned: i === 0,
        work_status: { kind: "working", title: "Background work" },
        open_todo_count: 19,
        status: i === 4 ? "archived" : "open",
        archived_at: i === 4 ? "2026-12-09" : null,
        created_at: "2026-12-08",
        last_activity_at: "2026-12-08",
        message_count: 0,
        reply_count: 0,
        root_message_id: null,
        summary: null,
        summary_updated_at: null,
        root_summary: "Summary",
        latest_reply: null,
      }) as const,
  );
  vi.spyOn(testDevice.api, "listBotTopics").mockImplementation(async (_, filter, before) => {
    if (filter === "archived") return { topics: topics.slice(4), next_before: null };
    return before
      ? { topics: topics.slice(3, 4), next_before: null }
      : { topics: topics.slice(0, 3), next_before: "next" };
  });
  render(BotsPage);
  const all = await screen.findByRole("button", { name: "All topics (4)" });
  expect(goto).not.toHaveBeenCalled();
  expect(screen.getByText("Pinned item")).toBeVisible();
  expect(screen.queryByText("Release notes")).toBeNull();
  expect(screen.queryByText("Background work")).toBeNull();
  expect(screen.queryByLabelText(/open todos/)).toBeNull();
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "release" } });
  expect(screen.getByText("Release notes")).toBeVisible();
  expect(screen.queryByText("Pinned item")).toBeNull();
  await fireEvent.click(all);
  const dialog = await screen.findByRole("dialog");
  expect(dialog).toHaveTextContent("Summary");
  expect(dialog).not.toHaveTextContent("Background work");
  expect(dialog).not.toHaveTextContent("19 open todos");
  await fireEvent.input(screen.getByLabelText("Filter by topic title"), { target: { value: "" } });
  await fireEvent.click(within(dialog).getByRole("button", { name: "Archived 1" }));
  await fireEvent.click(screen.getByText("Old discussion"));
  expect(goto).toHaveBeenCalledWith("/dashboard/bots/first?topic=topic4", { replaceState: false });
});
