import * as shellMode from "$lib/hooks/shellMode.svelte";
import Toaster from "../../src/lib/components/ui/sonner/sonner.svelte";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, onTestFinished, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import BotEntryPage from "../../src/pages/BotEntryPage.svelte";
import BotManagement from "../../src/pages/BotManagement.svelte";
import BotsPage from "../../src/routes/[[handle=handle]]/bots/+page.svelte";
import type { Bot, Schedule } from "../../src/api/types";

const goto = vi.hoisted(() => vi.fn(async () => {}));
vi.mock("$app/navigation", () => ({ goto }));

const first: Bot = {
  bot_id: "first",
  created_at: "2023-11-20T12:00:00Z",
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

test("Bot list shows latest activity and opens settings where topics can be filtered and opened", async () => {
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
        last_activity_at:
          i === 3 ? new Date(Date.now() - 2 * 86400000).toISOString() : "2026-12-08",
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
  vi.spyOn(testDevice.api, "getBotInstructions").mockResolvedValue("");
  vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([]);
  const list = render(BotsPage);
  await screen.findByText("2 days ago");
  expect(screen.queryByText(/\d+ topics/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Chat" })).toBeNull();
  expect(testDevice.api.listBots).toHaveBeenCalledWith(expect.any(AbortSignal), true);
  expect(screen.queryByText("Background work")).toBeNull();
  expect(screen.queryByLabelText(/open todos/)).toBeNull();
  expect(screen.queryByText("Pinned item")).toBeNull();
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "release" } });
  expect(screen.queryByText("Pontia")).toBeNull();
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "PONT" } });
  await fireEvent.click(screen.getByText("Pontia"));
  expect(goto).toHaveBeenCalledWith("/dashboard/bots/first/manage", {});
  goto.mockClear();
  await fireEvent.click(screen.getByRole("button", { name: "Bot actions" }));
  const settings = await screen.findByRole("menuitem", { name: "Bot settings" });
  expect(screen.getAllByRole("menuitem").map((item) => item.textContent?.trim())).toEqual([
    "Bot settings",
    "Reload Bot session",
    "Archive Bot",
    "Delete Bot",
  ]);
  await fireEvent.click(settings);
  expect(goto).toHaveBeenCalledWith("/dashboard/bots/first/manage", {});
  list.unmount();
  vi.mocked(testDevice.api.getBotMessages).mockClear();
  render(BotManagement, { botId: "first" });
  expect(await screen.findByText("Pinned item")).toBeVisible();
  expect(testDevice.api.getBotMessages).not.toHaveBeenCalled();
  expect(screen.getByRole("heading", { name: "Automation" })).toBeVisible();
  await fireEvent.click(screen.getByRole("button", { name: "Open chat" }));
  expect(goto).toHaveBeenCalledWith("/dashboard/bots/first", { replaceState: false });
  expect(screen.getByRole("button", { name: "Archive Bot" })).toBeDisabled();
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "release" } });
  expect(screen.getByText("Release notes")).toBeVisible();
  expect(screen.queryByText("Pinned item")).toBeNull();
  expect(screen.getByRole("tab", { name: "Active 1", selected: true })).toBeVisible();
  await fireEvent.click(screen.getByRole("tab", { name: "Archived 0" }));
  expect(screen.getByText("No matches")).toBeVisible();
  expect(screen.queryByRole("button", { name: /Release notes/ })).toBeNull();
  await fireEvent.input(screen.getByLabelText("Filter by topic title"), { target: { value: "" } });
  expect(screen.getByRole("tab", { name: "Archived 1", selected: true })).toBeVisible();
  await fireEvent.click(screen.getByText("Old discussion"));
  expect(goto).toHaveBeenCalledWith("/dashboard/bots/first?topic=topic4", { replaceState: false });
});

test("archived Bots are collapsed and their details are read-only", async () => {
  const archived = {
    ...first,
    bot_id: "old",
    name: "Old Bot",
    archived_at: "2026-12-25T00:00:00Z",
  };
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue([first, archived]);
  vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue({ topics: [], next_before: null });
  vi.spyOn(testDevice.api, "getBotMessages").mockReturnValue(new Promise(() => {}));
  vi.spyOn(testDevice.api, "getBotInstructions").mockResolvedValue("My instructions");
  const task = {
    delivery_target_kind: "bot",
    delivery_target_id: "old",
    enabled: false,
  } as Schedule;
  vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([
    task,
    { ...task, delivery_topic_id: "topic" },
    { ...task, delivery_target_id: "first" },
  ]);
  vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([]);
  const list = render(BotsPage);
  const toggle = await screen.findByRole("button", { name: "Archived 1" });
  expect(screen.queryByText("Old Bot")).toBeNull();
  await fireEvent.click(toggle);
  await fireEvent.click(screen.getByText("Old Bot"));
  expect(goto).toHaveBeenCalledWith("/dashboard/bots/old/manage", {});
  list.unmount();
  render(BotManagement, { botId: "old" });
  expect(await screen.findByRole("button", { name: "Unarchive" })).toBeEnabled();
  expect(screen.queryByRole("button", { name: "New topic" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Edit" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
  expect(testDevice.api.listBotClients).not.toHaveBeenCalled();
  const schedules = await screen.findByRole("button", { name: /Schedules.*2 disabled/ });
  await fireEvent.click(schedules);
  expect(goto).toHaveBeenCalledWith("/dashboard/schedules?bot=old", {});
  await fireEvent.click(screen.getByRole("button", { name: "View chat history" }));
  expect(goto).toHaveBeenCalledWith("/dashboard/bots/old", { replaceState: false });
});

test.each(["desktop", "mobile"])(
  "%s Bot settings discard a cancelled draft and save settings and instructions in the editor",
  async (layout) => {
    vi.spyOn(shellMode, "isMobileShell").mockReturnValue(layout === "mobile");
    const updated = {
      ...first,
      name: "Scout",
      description: "Research",
      avatar_shape: "mochi",
    } as const;
    vi.spyOn(testDevice.api, "listBots")
      .mockResolvedValueOnce([first])
      .mockResolvedValue([updated]);
    vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue({ topics: [], next_before: null });
    vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([]);
    vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([]);
    vi.spyOn(testDevice.api, "getBotInstructions").mockResolvedValue("Existing");
    const save = vi.spyOn(testDevice.api, "saveBot").mockResolvedValue(updated);
    const instructions = vi
      .spyOn(testDevice.api, "saveBotInstructions")
      .mockResolvedValue(undefined);
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    onTestFinished(() => {
      delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView;
    });
    render(Toaster);
    render(BotManagement, { botId: "first" });
    const edit = await screen.findByRole("button", { name: "Edit" });
    expect(screen.queryByText(first.bot_id)).toBeNull();
    expect(screen.queryByText(/2023/)).toBeNull();
    await fireEvent.click(edit);
    const sheet = await screen.findByRole("dialog", { name: "Edit Bot" });
    expect(sheet).toHaveAttribute("data-side", "right");
    if (layout === "mobile") {
      expect(sheet).toHaveClass("data-[side=right]:w-full");
      expect(sheet.querySelector("header button[type=submit]")).toHaveTextContent("Save");
    }
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
    const close = screen.getByRole("button", { name: layout === "mobile" ? "Back" : "Close" });
    await fireEvent.input(screen.getByLabelText("Name"), { target: { value: "Draft" } });
    await screen.findByText("Unsaved: Identity");
    await fireEvent.click(close);
    await screen.findByRole("alertdialog", { name: "Discard unsaved changes?" });
    await fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(screen.getByLabelText("Name")).toHaveValue("Draft");
    await fireEvent.click(close);
    await fireEvent.click(
      within(await screen.findByRole("alertdialog")).getByRole("button", {
        name: "Discard changes",
      }),
    );
    expect(save).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Edit configuration" }));
    await waitFor(() =>
      expect(scroll.mock.contexts).toContain(screen.getByText("Runtime").closest("section")),
    );
    await fireEvent.click(
      screen.getByRole("button", { name: layout === "mobile" ? "Back" : "Cancel" }),
    );
    await fireEvent.click(screen.getByRole("button", { name: /Custom.*1 line/ }));
    await waitFor(() =>
      expect(scroll.mock.contexts).toContain(screen.getByLabelText("AGENTS.md").closest("section")),
    );
    const name = screen.getByLabelText("Name");
    expect(name).toHaveValue("Pontia");
    const submit = screen.getByRole("button", { name: "Save" });
    await fireEvent.input(name, { target: { value: "  " } });
    expect(submit).toBeDisabled();
    await fireEvent.input(name, { target: { value: " Scout " } });
    await fireEvent.input(screen.getByLabelText(/Description/), {
      target: { value: " Research " },
    });
    await fireEvent.click(screen.getByRole("radio", { name: "Mochi" }));
    await fireEvent.input(screen.getByLabelText("AGENTS.md"), { target: { value: "New rules" } });
    await screen.findByText("Unsaved: Identity and Instructions");
    await fireEvent.click(submit);
    await screen.findByText("Saved settings for Scout");
    await screen.findByRole("heading", { name: "Scout" });
    expect(save).toHaveBeenCalledWith(
      expect.objectContaining({ name: "Scout", description: "Research", avatar_shape: "mochi" }),
      "first",
    );
    expect(instructions).toHaveBeenCalledWith("first", "New rules");
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    expect(goto).not.toHaveBeenCalled();
  },
);
