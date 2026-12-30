import "../shallowRouting";
vi.mock("../../src/device/hostContext", async (original) => ({
  ...(await original<typeof import("../../src/device/hostContext")>()),
  useDashboardHost: () => ({ activeDevice: { state: "online" } }),
}));
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import { createSampleData } from "../../mock/data";
import { initialInput } from "../../src/features/triggers/model";
import type { Trigger } from "../../src/api/triggers";
import en from "../../src/lib/i18n/en.json";
import type { Bot, BotMessagePage } from "../../src/api/types";
import { VisibleObserver, mockFileInfo } from "../components/fileCardFixture";
import BotChatPage from "../../src/pages/BotChatPage.svelte";
import BotChatPreviewHarness from "./BotChatPreviewHarness.svelte";
import type { BotUpdate } from "../../src/services/botChatStream";
import ShortcutManager from "../../src/lib/components/shortcuts/ShortcutManager.svelte";
import { workflowDetail, workflowListItem } from "../workflowFixture";

const stream = vi.hoisted(() => ({ push: (_update: BotUpdate) => {} }));
vi.mock("../../src/services/botChatStream", () => ({
  openBotChatStream: (_device: unknown, _id: string, onUpdate: (update: BotUpdate) => void) => {
    stream.push = onUpdate;
    return () => {};
  },
}));

const bot: Bot = {
  bot_id: "a",
  name: "Bot",
  description: null,
  avatar_shape: "classic",
  avatar_color: "blue",
  client_type: "pi",
  client_key: "default",
  model: "test",
  reasoning_effort: null,
};

beforeEach(() => {
  vi.spyOn(testDevice.fileApi, "inspectPath").mockResolvedValue({
    kind: "file",
    media_type: "application/octet-stream",
    binary: false,
  });
  vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([]);
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(56);
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return this.getAttribute("role") === "log" ? 640 : 56;
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(HTMLElement.prototype, "scrollTo");
});

test("renders Markdown links in source-prefixed user messages and Bot replies", async () => {
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [
      {
        id: "msg-user",
        kind: "user_input",
        content: '<source type="bot" />\n\nRead [guide](https://example.com/user)',
        status: "normal",
        created_at: "2026-11-20T00:00:00Z",
      },
      {
        id: "msg-bot",
        kind: "bot_reply",
        content: [
          "See [docs](https://example.com/docs).",
          "",
          "```ts",
          "const answer = 42;",
          "```",
          "",
          '<script>alert("unsafe")</script>',
        ].join("\n"),
        status: "normal",
        created_at: "2026-11-20T00:00:01Z",
      },
    ],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });

  const { container } = render(BotChatPage, { botId: bot.bot_id });

  const link = await screen.findByRole("link", { name: /docs/i });
  await waitFor(() => {
    expect(link).toHaveAttribute("href", "https://example.com/docs");
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");
  });
  await waitFor(() => {
    expect(container.querySelector("[data-code-block] code")).toHaveTextContent(
      "const answer = 42;",
    );
  });
  expect(container.querySelector("script")).not.toBeInTheDocument();

  expect(screen.getByRole("link", { name: /guide/i })).toHaveAttribute(
    "href",
    "https://example.com/user",
  );
});

test("shows failed message time in diagnostics and other times directly in the feed", async () => {
  const times = [
    "2026-11-20T00:00:00.000Z",
    "2026-11-20T00:00:01.000Z",
    "2026-11-20T00:00:02.000Z",
  ];
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [
      { id: "u", kind: "user_input", content: "Hi", status: "failed", created_at: times[0] },
      { id: "r", kind: "bot_reply", content: "Hello", status: "normal", created_at: times[1] },
      {
        id: "n",
        kind: "session.exited",
        session_id: "s",
        turn_id: null,
        failure: { category: "network" as const, summary: "Connection lost", retryable: true },
        created_at: times[2],
      },
    ],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });
  render(BotChatPage, { botId: bot.bot_id });
  const log = await screen.findByRole("log");
  await waitFor(() => expect(log.querySelectorAll("[data-bot-entry-id]")).toHaveLength(3));
  const failed = log.querySelector<HTMLElement>('[data-bot-entry-id="u"]')!;
  expect(failed.querySelector("time")).toBeNull();
  await fireEvent.click(within(failed).getByRole("button", { name: "Details" }));
  await within(failed).findByText("Diagnostic details");
  ["u", "r", "n"].forEach((id, index) => {
    const row = log.querySelector(`[data-bot-entry-id="${id}"]`)!;
    expect(row.querySelector("time")).toHaveAttribute("datetime", times[index]);
  });
});

test.each([
  ["/tmp/report.md", "/tmp/report.md"],
  ["reports/report.md", "/bot/a/reports/report.md"],
])("opens %s from a historical Bot reply in the file preview panel", async (href, path) => {
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [
      {
        id: "reply",
        kind: "bot_reply",
        content: `[查看报告](${href})`,
        status: "normal",
        created_at: "2026-11-20T00:00:00Z",
      },
    ],
    file_link_session: { session_id: "previous", workspace: "/bot/a" },
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    next_before: null,
    status: { kind: "idle" },
  });
  const read = vi
    .spyOn(testDevice.fileApi, "pathFileContent")
    .mockResolvedValue(new Response("# Report"));
  render(BotChatPreviewHarness, { botId: bot.bot_id });

  await fireEvent.click(await screen.findByRole("link", { name: "Preview report.md" }));
  await within(screen.getByRole("complementary")).findByRole("heading", { name: "Report" });
  expect(read).toHaveBeenCalledWith("previous", path, expect.any(AbortSignal));
});

function chatWith(processing: boolean, count = 1, workingOn: string | null = null) {
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: Array.from({ length: count }, (_, index) => ({
      id: `msg-${index}`,
      kind: "user_input",
      content: index === 0 ? "Hello" : `Message ${index}`,
      status: "normal",
      created_at: new Date(index).toISOString(),
    })),
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: processing
      ? { kind: "processing" }
      : workingOn
        ? { kind: "working", title: workingOn }
        : { kind: "idle" },
  });
  render(BotChatPage, { botId: bot.bot_id });
  return screen.findByRole("log");
}

test("mounts only the visible window of a full Bot history page", async () => {
  const log = await chatWith(false, 50);
  await waitFor(() => {
    const rows = log.querySelectorAll("[data-bot-entry-id]");
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.length).toBeLessThan(30);
  });
});

test("a live Bot reply shows its attachments as a card and downloads them", async () => {
  const latest: BotMessagePage = {
    bot,
    entries: [],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  };
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue(latest);
  const download = vi
    .spyOn(testDevice.fileApi, "pathFileContent")
    .mockResolvedValue(new Response("workbook", { headers: { "Content-Length": "8" } }));
  const save = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByRole("log");
  const reply = replies(["The workbook is ready.", "/work/Pontia项目描述.xlsx"])[0];
  latest.entries = [reply];
  latest.file_link_session = { session_id: "main", workspace: "/work" };
  stream.push({ type: "message", message: reply });
  expect(await screen.findByText("The workbook is ready.")).toBeInTheDocument();
  await fireEvent.click(
    await screen.findByRole("button", { name: "Download Pontia项目描述.xlsx" }),
  );
  expect(download).toHaveBeenCalledWith(
    "main",
    "/work/Pontia项目描述.xlsx",
    expect.any(AbortSignal),
  );
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.instances[0]).toHaveProperty("download", "Pontia项目描述.xlsx");
});

/** Bot replies, each with its text and an attachments block of the given paths. */
function replies(...messages: [string, ...string[]][]) {
  return messages.map(([text, ...paths], index) => ({
    id: `bmsg-${index}`,
    kind: "bot_reply" as const,
    content: [text, "", "```attachments", ...paths, "```"].join("\n"),
    status: "normal" as const,
    created_at: `2026-11-20T00:00:0${index}Z`,
  }));
}

function attachments(...messages: string[][]) {
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: replies(
      ...messages.map((names, i): [string, ...string[]] => [
        `Reply ${i}`,
        ...names.map((name) => `/work/${name}`),
      ]),
    ),
    file_link_session: { session_id: "main", workspace: "/work" },
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: "main",
    generation_notice: null,
    next_before: null,
    status: { kind: "idle" },
  });
}

test("shows an attached image inline and enlarges it in the image viewer", async () => {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:bot-image");
  mockFileInfo();
  const read = vi
    .spyOn(testDevice.fileApi, "pathFileContent")
    .mockResolvedValue(new Response("png", { headers: { "Content-Type": "image/png" } }));
  attachments(["chart.png"]);
  render(BotChatPreviewHarness, { botId: bot.bot_id });

  const enlarge = await screen.findByRole("button", { name: "Enlarge chart.png" });
  expect(within(enlarge).getByRole("img", { name: "chart.png" })).toHaveAttribute(
    "src",
    "blob:bot-image",
  );
  expect(read).toHaveBeenCalledWith("main", "/work/chart.png");
  expect(screen.getByText("Reply 0")).toBeInTheDocument();
  await fireEvent.click(enlarge);
  const viewer = await screen.findByRole("dialog");
  expect(within(viewer).queryByRole("button", { name: "Next image" })).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Download chart.png" })).toBeInTheDocument();
});

test("pages the image viewer only within one message's attachments", async () => {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  mockFileInfo();
  vi.spyOn(testDevice.previews, "imageUrl").mockImplementation(async (_s, path) => `blob:${path}`);
  attachments(["before.png"], ["a.png", "b.png"]);
  render(BotChatPreviewHarness, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Enlarge a.png" }));
  const viewer = await screen.findByRole("dialog");
  expect(within(viewer).getByRole("button", { name: "Previous image" })).toBeDisabled();
  await fireEvent.click(within(viewer).getByRole("button", { name: "Next image" }));
  expect(within(viewer).getByRole("heading", { name: "b.png", hidden: true })).toBeInTheDocument();
  expect(within(viewer).getByRole("button", { name: "Next image" })).toBeDisabled();
});

test("opens an attached text file in the file preview panel and leaves binary files download-only", async () => {
  const read = vi
    .spyOn(testDevice.fileApi, "pathFileContent")
    .mockResolvedValue(new Response("# Notes\n"));
  attachments(["notes.md", "bundle.zip"]);
  render(BotChatPreviewHarness, { botId: bot.bot_id });

  expect(await screen.findByRole("button", { name: "Download bundle.zip" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Preview bundle.zip" })).not.toBeInTheDocument();
  await fireEvent.click(screen.getByRole("button", { name: "Preview notes.md" }));
  await within(screen.getByRole("complementary")).findByRole("heading", { name: "Notes" });
  expect(Object.fromEntries(new URLSearchParams(location.search))).toEqual({
    panel: "files",
    file: "/work/notes.md",
    fileSession: "main",
  });
  expect(read).toHaveBeenCalledWith("main", "/work/notes.md", expect.any(AbortSignal));
});

test("a Bot reply with an invalid attachments block shows it as a code block", async () => {
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: replies(["See below.", "/work/a.txt", "b.txt"]),
    file_link_session: { session_id: "main", workspace: "/work" },
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: "main",
    generation_notice: null,
    next_before: null,
    status: { kind: "idle" },
  });
  render(BotChatPage, { botId: bot.bot_id });
  expect(await screen.findByText(/b\.txt/)).toBeInTheDocument();
  expect(document.querySelector("[data-shared-file]")).not.toBeInTheDocument();
});

test("shows message bubble placeholders until the first page of messages arrives", async () => {
  let resolve!: (page: BotMessagePage) => void;
  vi.spyOn(testDevice.api, "getBotMessages").mockReturnValue(
    new Promise((done) => {
      resolve = done;
    }),
  );
  render(BotChatPage, { botId: bot.bot_id });
  const skeleton = screen.getByRole("status", { name: "Loading conversation" });
  expect(skeleton).toHaveAttribute("data-bot-conversation-skeleton");
  expect(screen.queryByText("Loading…")).not.toBeInTheDocument();
  resolve({
    bot,
    entries: [],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });
  await screen.findByRole("log", { name: "Messages" });
  expect(screen.queryByRole("status", { name: "Loading conversation" })).not.toBeInTheDocument();
});

class BottomObserver {
  static instances: BottomObserver[] = [];
  target: Element | null = null;
  constructor(
    private readonly callback: IntersectionObserverCallback,
    readonly options?: IntersectionObserverInit,
  ) {
    BottomObserver.instances.push(this);
  }
  observe(target: Element) {
    this.target = target;
  }
  disconnect() {}
  trigger(isIntersecting: boolean) {
    this.callback(
      [{ isIntersecting, target: this.target } as IntersectionObserverEntry],
      this as never,
    );
  }
}

async function feedBottom(log: HTMLElement) {
  await waitFor(() =>
    expect(BottomObserver.instances.some((item) => item.options?.root === log)).toBe(true),
  );
  return BottomObserver.instances.findLast((item) => item.options?.root === log)!;
}

test("shows a scroll-down button away from the bottom of the Bot feed and follows to the end when clicked", async () => {
  BottomObserver.instances = [];
  vi.stubGlobal("IntersectionObserver", BottomObserver);
  const scrollTo = vi.fn();
  Object.defineProperty(HTMLElement.prototype, "scrollTo", { configurable: true, value: scrollTo });
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return this.getAttribute("role") === "log" ? 4000 : 56;
  });
  const log = await chatWith(false, 50);
  const bottom = await feedBottom(log);

  bottom.trigger(false);
  const button = await screen.findByRole("button", { name: /scroll to bottom/i });
  scrollTo.mockClear();
  await fireEvent.click(button);

  expect(scrollTo).toHaveBeenCalledWith(expect.objectContaining({ top: 4000 - 640 }));
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: /scroll to bottom/i })).not.toBeInTheDocument(),
  );
});

test("shows that an answered Bot is still working until its session becomes idle", async () => {
  const latest: BotMessagePage = {
    bot,
    entries: [],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "busy" },
  };
  const fetch = vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue(latest);
  render(BotChatPage, { botId: bot.bot_id });

  expect(await screen.findByText("Still working")).toBeInTheDocument();
  fetch.mockResolvedValue({ ...latest, status: { kind: "idle" } });
  stream.push({ type: "changed" });
  await waitFor(() => expect(screen.queryByText("Still working")).not.toBeInTheDocument());
});

test("hides the scroll-down button at the bottom of the Bot feed", async () => {
  BottomObserver.instances = [];
  vi.stubGlobal("IntersectionObserver", BottomObserver);
  const log = await chatWith(false, 3);
  const bottom = await feedBottom(log);

  bottom.trigger(false);
  await screen.findByRole("button", { name: /scroll to bottom/i });
  bottom.trigger(true);

  await waitFor(() =>
    expect(screen.queryByRole("button", { name: /scroll to bottom/i })).not.toBeInTheDocument(),
  );
});

test("shows the files opened before in an empty Artifacts tab and reopens one from the list", async () => {
  localStorage.clear();
  const read = vi
    .spyOn(testDevice.fileApi, "pathFileContent")
    .mockImplementation(async (_session, path) => new Response(`# ${path.slice(6, -3)}\n`));
  attachments(["notes.md", "plan.md"]);
  const first = render(BotChatPreviewHarness, { botId: bot.bot_id });

  await fireEvent.click(await screen.findByRole("button", { name: "Sidebar" }));
  await fireEvent.click(screen.getByRole("tab", { name: "Artifacts" }));
  expect(await screen.findByText("No recently opened artifacts")).toBeVisible();

  await fireEvent.click(screen.getByRole("button", { name: "Preview notes.md" }));
  const panel = screen.getByRole("complementary");
  await within(panel).findByRole("heading", { name: "notes" });
  await fireEvent.click(screen.getByRole("button", { name: "Preview plan.md" }));
  await within(panel).findByRole("heading", { name: "plan" });
  await fireEvent.click(within(panel).getByRole("button", { name: "Close file" }));

  // After a reload the list is still there, newest first.
  first.unmount();
  render(BotChatPreviewHarness, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Sidebar" }));
  await fireEvent.click(screen.getByRole("tab", { name: "Artifacts" }));
  const list = await screen.findByRole("region", { name: "Recently opened" });
  expect(
    within(list)
      .getAllByRole("button", { name: /^Preview/ })
      .map((button) => button.getAttribute("title")),
  ).toEqual(["/work/plan.md", "/work/notes.md"]);

  read.mockClear();
  await fireEvent.click(within(list).getByRole("button", { name: "Preview notes.md" }));
  await within(screen.getByRole("complementary")).findByRole("heading", { name: "notes" });
  expect(read).toHaveBeenCalledWith("main", "/work/notes.md", expect.any(AbortSignal));

  await fireEvent.click(screen.getByRole("button", { name: "Close file" }));
  await fireEvent.click(await screen.findByRole("button", { name: "Clear list" }));
  expect(await screen.findByText("No recently opened artifacts")).toBeVisible();
});

test("the sidebar button shows the open todo count and reopens the tab last used on the page", async () => {
  localStorage.clear();
  const bookmarks = vi.spyOn(testDevice.api, "getBotBookmarks").mockResolvedValue([]);
  const todos = vi
    .spyOn(testDevice.api, "getBotTodos")
    .mockResolvedValue({ open: [], recently_resolved: [] });
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [],
    next_before: null,
    file_link_session: null,
    open_todo_count: 5,
    main_open_todo_count: 3,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });
  const first = render(BotChatPreviewHarness, { botId: bot.bot_id });
  const button = await screen.findByRole("button", { name: "Sidebar, 3 todos" });
  await fireEvent.mouseEnter(button);
  await waitFor(() => expect(todos).toHaveBeenCalledTimes(1));
  expect(button).toHaveTextContent("3");
  expect(button).toHaveAttribute("aria-pressed", "false");

  await fireEvent.click(button);
  expect(button).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("tab", { name: /Messages/ })).toHaveAttribute("aria-selected", "true");
  expect(await screen.findByText("No todos")).toBeVisible();
  await fireEvent.click(button);
  await waitFor(() => expect(screen.queryByRole("complementary")).not.toBeInTheDocument());
  await fireEvent.click(button);
  expect(await screen.findByText("No todos")).toBeVisible();
  expect(todos).toHaveBeenCalledTimes(1);
  expect(bookmarks).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("tab", { name: "Artifacts" }));
  await fireEvent.click(button);
  await waitFor(() => expect(screen.queryByRole("complementary")).not.toBeInTheDocument());
  await fireEvent.click(button);
  expect(screen.getByRole("tab", { name: "Artifacts" })).toHaveAttribute("aria-selected", "true");
  await fireEvent.click(button);
  await waitFor(() => expect(button).toHaveAttribute("aria-pressed", "false"));

  // Another Bot chat page starts on Todo.
  first.unmount();
  render(BotChatPreviewHarness, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Sidebar, 3 todos" }));
  expect(screen.getByRole("tab", { name: /Messages/ })).toHaveAttribute("aria-selected", "true");
});

test("a switched Bot chat consumes the message jump and preserves other query parameters", async () => {
  emptyBotChat();
  history.replaceState(
    { deviceSwitch: true },
    "",
    "/bots/a?panel=search&workspace=one&message=once&custom=two#chat",
  );
  dispatchEvent(new PopStateEvent("popstate"));
  render(BotChatPage, { botId: bot.bot_id });
  await waitFor(() => expect(location.search).toBe("?panel=search&workspace=one&custom=two"));
  expect(location.hash).toBe("#chat");
});

test("Bot shortcuts move between Bots in directory order and wrap", async () => {
  const bots = [bot, { ...bot, bot_id: "b", name: "Second" }];
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue(bots);
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });
  history.replaceState({}, "", "/bots/a?panel=search&message=old-message");
  render(ShortcutManager);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByRole("log");
  await waitFor(() => expect(testDevice.api.listBots).toHaveBeenCalled());
  await waitFor(() => expect(location.search).toBe("?panel=search"));

  await fireEvent.keyDown(window, { code: "KeyB", altKey: true });
  await waitFor(() => expect(location.pathname).toBe("/dashboard/bots/b"));
  expect(location.search).toBe("?panel=search");
  history.replaceState({}, "", "/bots/a?panel=search&message=old-message");
  await fireEvent.keyDown(window, { code: "KeyB", altKey: true, shiftKey: true });
  await waitFor(() => expect(location.pathname).toBe("/dashboard/bots/b"));
  expect(location.search).toBe("?panel=search");
});

test("opens bookmarked messages from a link and remembers the list across panel tabs", async () => {
  emptyBotChat();
  vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({ open: [], recently_resolved: [] });
  vi.spyOn(testDevice.api, "getBotBookmarks").mockResolvedValue([
    {
      id: "saved",
      kind: "user_input",
      content: "Review the release notes",
      status: "normal",
      created_at: "2026-12-09T08:00:00Z",
      bookmarked_at: "2026-12-09T09:00:00Z",
    },
  ]);
  history.replaceState({}, "", "/bots/a?panel=todo&list=bookmarks");
  render(BotChatPage, { botId: bot.bot_id });
  expect(await screen.findByRole("button", { name: /Review the release notes/ })).toBeVisible();
  await fireEvent.click(screen.getByRole("tab", { name: "Artifacts" }));
  await waitFor(() => expect(location.search).toBe("?panel=files"));
  await fireEvent.click(screen.getByRole("tab", { name: "Messages" }));
  expect(await screen.findByRole("button", { name: /Review the release notes/ })).toBeVisible();
  expect(location.search).toBe("?panel=todo&list=bookmarks");
  await fireEvent.click(screen.getByRole("tab", { name: "Todo 0" }));
  await waitFor(() => expect(location.search).toBe("?panel=todo"));
});

test("Bot panel shortcut opens the panel and cycles its tabs in both directions", async () => {
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });
  vi.spyOn(testDevice.api, "getBotBookmarks").mockResolvedValue([]);
  history.replaceState({}, "", "/bots/a");
  render(ShortcutManager);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByRole("log");

  await fireEvent.keyDown(window, { code: "KeyP", altKey: true });
  await waitFor(() =>
    expect(screen.getByRole("tab", { name: "Automation" })).toHaveAttribute(
      "aria-selected",
      "true",
    ),
  );
  await fireEvent.keyDown(window, { code: "KeyP", altKey: true, shiftKey: true });
  await waitFor(() =>
    expect(screen.getByRole("tab", { name: /Messages/ })).toHaveAttribute("aria-selected", "true"),
  );
});

test("opens a workflow reference from the desktop Bot conversation", async () => {
  vi.mocked(testDevice.api.listWorkflows).mockResolvedValue([workflowListItem]);
  vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue(workflowDetail);
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [
      {
        id: "workflow-reference",
        kind: "user_input",
        content: '<workflow workflow_id="wf_mobile">Mobile release</workflow>',
        status: "normal",
        created_at: "2026-11-20T00:00:00Z",
      },
    ],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });
  history.replaceState({}, "", "/bots/a");
  render(BotChatPage, { botId: bot.bot_id });

  await fireEvent.click(
    await screen.findByRole("button", { name: "Open workflow Mobile release" }),
  );

  expect(await screen.findByRole("heading", { name: "Mobile release" })).toBeVisible();
  expect(screen.getByRole("tab", { name: /Automation/ })).toHaveAttribute("aria-selected", "true");
});

test("opens an inline workflow entry with live workflow data", async () => {
  vi.mocked(testDevice.api.listWorkflows).mockResolvedValue([workflowListItem]);
  vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue(workflowDetail);
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [
      {
        id: "wf_mobile",
        kind: "workflow",
        workflow_id: "wf_mobile",
        title: "Creation snapshot",
        created_at: "2026-11-20T00:00:00Z",
      },
    ],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });
  history.replaceState({}, "", "/bots/a");
  render(BotChatPage, { botId: bot.bot_id });

  const card = await screen.findByRole("button", { name: "Open workflow Mobile release" });
  expect(within(card).getByText("Running")).toBeVisible();
  expect(within(card).getByText("0/1 nodes")).toBeVisible();
  await fireEvent.click(card);

  expect(await screen.findByRole("heading", { name: "Mobile release" })).toBeVisible();
  expect(screen.getByRole("tab", { name: /Automation/ })).toHaveAttribute("aria-selected", "true");
});

test("falls back to an inline workflow entry snapshot", async () => {
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [
      {
        id: "wf_mobile",
        kind: "workflow",
        workflow_id: "wf_mobile",
        title: "Creation snapshot",
        created_at: "2026-11-20T00:00:00Z",
      },
    ],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });
  history.replaceState({}, "", "/bots/a");
  render(BotChatPage, { botId: bot.bot_id });

  const card = await screen.findByRole("button", { name: "Open workflow Creation snapshot" });
  expect(within(card).getByText("Creation snapshot")).toBeVisible();
  expect(within(card).getByText("wf_mobile")).toBeVisible();
});

function emptyBotChat() {
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [],
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });
}

test("on wide screens the URL keeps the side panel and its tab without adding history", async () => {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query === "(min-width: 1024px)",
    addEventListener() {},
    removeEventListener() {},
  }));
  emptyBotChat();
  const entries = history.length;
  const first = render(BotChatPreviewHarness, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Sidebar" }));
  expect(screen.getByRole("complementary", { name: "Sidebar" })).toBeVisible();
  expect(location.search).toBe("?panel=todo");
  await fireEvent.click(screen.getByRole("tab", { name: "Search" }));
  expect(location.search).toBe("?panel=search");
  expect(history.length).toBe(entries);
  expect(localStorage.length).toBe(0);

  // A reload of the same URL reopens the panel on its tab.
  first.unmount();
  render(BotChatPreviewHarness, { botId: bot.bot_id });
  const panel = await screen.findByRole("complementary", { name: "Sidebar" });
  expect(within(panel).getByRole("tab", { name: "Search" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await fireEvent.click(within(panel).getByRole("button", { name: "Close" }));
  expect(location.search).toBe("");
  expect(history.length).toBe(entries);
  expect(screen.queryByRole("complementary", { name: "Sidebar" })).not.toBeInTheDocument();
});

test("an unknown tab in the URL leaves the Bot panel closed", async () => {
  emptyBotChat();
  history.replaceState({}, "", "?panel=unknown");
  render(BotChatPreviewHarness, { botId: bot.bot_id });
  expect(await screen.findByRole("button", { name: "Sidebar" })).toHaveAttribute(
    "aria-pressed",
    "false",
  );
  expect(screen.queryByRole("complementary", { name: "Sidebar" })).toBeNull();
});

test("on narrower screens Back closes the side panel and closing it goes back", async () => {
  emptyBotChat();
  const url = location.href;
  render(BotChatPreviewHarness, { botId: bot.bot_id });
  const button = await screen.findByRole("button", { name: "Sidebar" });
  expect(screen.queryByRole("complementary", { name: "Sidebar" })).not.toBeInTheDocument();

  await fireEvent.click(button);
  expect(screen.getByRole("complementary", { name: "Sidebar" })).toBeVisible();
  expect(location.search).toBe("?panel=todo");
  // Switching tabs replaces the entry the panel added, so one Back closes it.
  await fireEvent.click(screen.getByRole("tab", { name: "Search" }));
  expect(location.search).toBe("?panel=search");
  history.back();
  await waitFor(() => expect(button).toHaveAttribute("aria-pressed", "false"));
  expect(location.href).toBe(url);

  history.forward();
  await waitFor(() => expect(button).toHaveAttribute("aria-pressed", "true"));
  expect(screen.getByRole("tab", { name: "Search" })).toHaveAttribute("aria-selected", "true");
  await fireEvent.click(screen.getByRole("button", { name: "Close" }));
  await waitFor(() => expect(button).toHaveAttribute("aria-pressed", "false"));
  expect(location.href).toBe(url);
  expect(localStorage.length).toBe(0);
});

function unansweredPage(entries: BotMessagePage["entries"]): BotMessagePage {
  return {
    bot,
    entries,
    generation_notice: null,
    notice_session_id: "s",
    file_link_session: null,
    next_before: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    status: { kind: "idle" },
  };
}

const firstUnanswered = [
  {
    id: "first-input",
    no_reply: true,
    kind: "user_input" as const,
    content: "Earlier message",
    status: "normal" as const,
    created_at: "2026-11-20T00:00:00Z",
  },
];

test.each([0, 600, 2000])(
  "uses the send time for the no-reply grace period (age %i ms)",
  async (age) => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    try {
      const input = { ...firstUnanswered[0], created_at: new Date(Date.now() - age).toISOString() };
      vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue(unansweredPage([input]));
      render(BotChatPage, { botId: bot.bot_id });
      await screen.findByText(input.content);
      const retry = () => screen.queryByRole("button", { name: "Retry" });
      if (age < 1500) {
        expect(retry()).toBeNull();
        await vi.advanceTimersByTimeAsync(1499 - age);
        expect(retry()).toBeNull();
        await vi.advanceTimersByTimeAsync(1);
      }
      expect(retry()).toBeVisible();
    } finally {
      vi.useRealTimers();
    }
  },
);

test.each(["busy", "reply", "cleared"] as const)(
  "cancels the no-reply grace period on %s",
  async (update) => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    try {
      const input = { ...firstUnanswered[0], created_at: new Date().toISOString() };
      const page = unansweredPage([input]);
      vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(async () =>
        structuredClone(page),
      );
      render(BotChatPage, { botId: bot.bot_id });
      await screen.findByText(input.content);
      await vi.advanceTimersByTimeAsync(1000);
      const retry = () => screen.queryByRole("button", { name: "Retry" });
      expect(retry()).toBeNull();
      if (update === "busy") page.status = { kind: "processing" };
      if (update === "cleared") input.no_reply = false;
      if (update === "reply")
        page.entries.push({
          ...input,
          kind: "bot_reply",
          id: "reply",
          content: "Done",
          created_at: new Date().toISOString(),
        });
      stream.push({ type: "changed" });
      await vi.advanceTimersByTimeAsync(500);
      expect(retry()).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  },
);

test("offers retry only for the latest unanswered turn while the Bot is idle", async () => {
  const page = unansweredPage([
    ...firstUnanswered,
    {
      id: "second-input",
      no_reply: true,
      kind: "user_input",
      content: "Latest message",
      status: "normal",
      created_at: "2026-11-20T00:00:02Z",
    },
  ]);
  vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(async () => structuredClone(page));
  render(BotChatPage, { botId: bot.bot_id });
  const log = within(await screen.findByRole("log"));
  const action = await log.findByRole("button", { name: "Retry" });
  expect(action.closest("[data-bot-entry-id]")).toHaveAttribute(
    "data-bot-entry-id",
    "second-input",
  );

  page.status = { kind: "processing" };
  stream.push({ type: "changed" });
  await waitFor(() => expect(log.queryByRole("button", { name: "Retry" })).toBeNull());
  page.status = { kind: "idle" };
  stream.push({ type: "changed" });
  await log.findByRole("button", { name: "Retry" });
  page.entries.push({
    id: "failed",
    kind: "turn.failed",
    session_id: "s",
    turn_id: "t",
    failure: { category: "network" as const, summary: "Connection lost", retryable: true },
    created_at: "2026-11-20T00:00:03Z",
  });
  stream.push({ type: "changed" });
  const notice = await log.findByRole("status");
  expect(within(notice).getByRole("button", { name: "Retry" })).toBe(
    log.getByRole("button", { name: "Retry" }),
  );
  await fireEvent.click(within(notice).getByRole("button", { name: "Details" }));
  page.entries.push({
    id: "second-failure",
    kind: "session.error",
    session_id: "s",
    turn_id: null,
    failure: { category: "auth", summary: "Sign-in expired", retryable: false },
    created_at: "2026-11-20T00:00:04Z",
  });
  stream.push({ type: "changed" });
  const group = within(await log.findByRole("group"));
  expect(group.getByRole("button", { name: "Collapse", expanded: true })).toBeVisible();
  expect(group.getByRole("button", { name: /sign in/i })).toBeVisible();
  expect(group.getByRole("button", { name: /Connection lost/ })).toBeVisible();
  page.entries.push({
    no_reply: false,
    id: "reply",
    kind: "bot_reply",
    status: "normal",
    content: "Done",
    created_at: "2026-11-20T00:00:05Z",
  });
  stream.push({ type: "changed" });
  await log.findByText("Done");
  expect(log.queryByText(/Connection lost/)).toBeNull();
  expect(document.querySelector('[data-bot-entry-id="failed"]')).toBeNull();
  expect(log.queryByRole("button", { name: "Retry" })).toBeNull();
});

test("retries the single outstanding input behind consecutive Session failures", async () => {
  const input = firstUnanswered[0];
  const notices = [1, 2].map((index) => ({
    kind: "session.error" as const,
    id: "failure-" + index,
    session_id: "s",
    turn_id: null,
    failure: { category: "network" as const, summary: "Disconnected", retryable: true },
    created_at: `2026-11-20T00:00:0${index}Z`,
  }));
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue(unansweredPage([input, ...notices]));
  const reload = vi.spyOn(testDevice.api, "reloadBot").mockResolvedValue();
  const send = vi
    .spyOn(testDevice.api, "sendBotMessage")
    .mockResolvedValue({ ...input, id: "new" });
  render(BotChatPage, { botId: bot.bot_id });
  const group = within(await screen.findByRole("group", { name: "2 errors · Oldest first" }));
  await fireEvent.click(group.getByRole("button", { name: "Retry" }));
  await waitFor(() => expect(send).toHaveBeenCalledExactlyOnceWith(bot.bot_id, input.content));
  expect(reload).toHaveBeenCalledExactlyOnceWith(bot.bot_id);
});

test.each(["auth", "quota"] as const)("opens the recovery action for %s", async (category) => {
  const page = unansweredPage([
    ...firstUnanswered,
    {
      id: "failure",
      kind: "turn.failed",
      session_id: "s",
      turn_id: "t",
      created_at: "2026-11-20T00:00:01Z",
      failure: { category, summary: "Provider rejected request", retryable: false },
    },
  ]);
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue(page);
  const client = {
    ...createSampleData().agentClients[0],
    client_type: bot.client_type,
    client_key: bot.client_key,
    auth_supported: true,
  };
  vi.spyOn(testDevice.api, "listAgentClients").mockResolvedValue([client]);
  const auth = vi.spyOn(testDevice.api, "getAgentClientAuth").mockResolvedValue({
    state: "unauthenticated",
    checked_at: "2026-11-20T00:00:01Z",
    supports_logout: false,
    methods: [
      {
        id: "account",
        label: "Account",
        kind: "device_code",
        recommended: true,
        remote_compatible: true,
        start_fields: [],
      },
    ],
  });
  render(BotChatPage, { botId: bot.bot_id });
  const notice = within(await within(await screen.findByRole("log")).findByRole("status"));
  if (category === "auth") {
    await fireEvent.click(notice.getByRole("button", { name: /sign in/i }));
    expect(auth).toHaveBeenCalledExactlyOnceWith(client);
    expect(await screen.findByRole("dialog")).toBeVisible();
  } else {
    expect(notice.queryByRole("button", { name: "Retry" })).toBeNull();
    await fireEvent.click(notice.getByRole("button", { name: "Choose model" }));
    expect(location.pathname).toBe("/dashboard/bots/a/manage");
  }
});

test("a recorded delivery failure suppresses no_reply even before the status updates", async () => {
  const failure = {
    category: "network" as const,
    summary: "Delivery unavailable",
    retryable: true,
  };
  const input = { ...firstUnanswered[0], failure };
  const page = unansweredPage([input]);
  vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(async () => structuredClone(page));
  render(BotChatPage, { botId: bot.bot_id });
  const log = within(await screen.findByRole("log"));
  await log.findByText(input.content);
  expect(log.queryByRole("button", { name: "Retry" })).toBeNull();
  page.entries = [{ ...input, status: "failed" }];
  stream.push({ type: "changed" });
  const resend = await log.findByRole("button", { name: "Resend" });
  expect(log.getByText(/Network connection failed/)).toHaveAttribute("title", failure.summary);
  const retry = vi
    .spyOn(testDevice.api, "retryBotMessage")
    .mockResolvedValue({ ...input, status: "normal" });
  await fireEvent.click(resend);
  expect(retry).toHaveBeenCalledExactlyOnceWith(bot.bot_id, input.id);
});

test("an external reply removes retry without adding a chat message", async () => {
  const input = { ...firstUnanswered[0] };
  const page = unansweredPage([input]);
  vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(async () => structuredClone(page));
  render(BotChatPage, { botId: bot.bot_id });
  const log = within(await screen.findByRole("log"));
  await log.findByRole("button", { name: "Retry" });
  input.no_reply = false;
  stream.push({ type: "changed" });
  await waitFor(() => expect(log.queryByRole("button", { name: "Retry" })).toBeNull());
});

test("reloads before visibly resending the unanswered input with its quote and attachment", async () => {
  const input =
    '<user_quote message_id="bmsg_0193a000-0000-7000-8000-000000000002" speaker="Bot">Review this</user_quote>\n' +
    '<user_uploads note="Temporary files; copy any you need into the workspace.">\n' +
    '<user_upload path="/device/report.txt">report.txt</user_upload>\n' +
    "</user_uploads>\nLooks good";
  const page = unansweredPage([
    {
      id: "input",
      kind: "user_input",
      content: input,
      no_reply: true,
      status: "normal",
      created_at: "2026-11-20T00:00:00Z",
    },
  ]);
  vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(async () => structuredClone(page));
  const reload = vi.spyOn(testDevice.api, "reloadBot").mockResolvedValue();
  const retriedInput = {
    id: "retried-input",
    kind: "user_input" as const,
    content: input,
    status: "normal" as const,
    created_at: "2026-11-20T00:00:02Z",
  };
  const send = vi.spyOn(testDevice.api, "sendBotMessage").mockImplementation(async () => {
    page.entries.push(retriedInput);
    return retriedInput;
  });
  render(BotChatPage, { botId: bot.bot_id });

  await fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
  await waitFor(() => expect(send).toHaveBeenCalledExactlyOnceWith(bot.bot_id, input));
  expect(reload.mock.invocationCallOrder[0]).toBeLessThan(send.mock.invocationCallOrder[0]);
  await waitFor(() =>
    expect(
      screen.getByRole("log").querySelector('[data-bot-entry-id="retried-input"]'),
    ).not.toBeNull(),
  );
});

test("ignores repeated retry clicks while reload is pending", async () => {
  const page = unansweredPage([...firstUnanswered]);
  vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(async () => structuredClone(page));
  let finish!: () => void;
  const reload = vi.spyOn(testDevice.api, "reloadBot").mockImplementation(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
  );
  const send = vi.spyOn(testDevice.api, "sendBotMessage").mockResolvedValue({
    id: "retried-input",
    kind: "user_input",
    content: "Earlier message",
    status: "normal",
    created_at: "2026-11-20T00:00:02Z",
  });
  render(BotChatPage, { botId: bot.bot_id });
  const action = await screen.findByRole("button", { name: "Retry" });
  await fireEvent.click(action);
  await waitFor(() => expect(action).toBeDisabled());
  await fireEvent.click(action);
  expect(reload).toHaveBeenCalledOnce();
  expect(send).not.toHaveBeenCalled();
  finish();
  await waitFor(() => expect(send).toHaveBeenCalledOnce());
});

test("a legacy workflow link is replaced and clears when the user returns to the list", async () => {
  attachments(["notes.md"]);
  vi.mocked(testDevice.api.listWorkflows).mockResolvedValue([workflowListItem]);
  vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue(workflowDetail);
  history.replaceState({}, "", "/bots/a?workflow=wf_mobile");
  const entries = history.length;
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByRole("heading", { name: "Mobile release" });
  expect(Object.fromEntries(new URLSearchParams(location.search))).toEqual({
    panel: "automation",
    workflow: "wf_mobile",
  });
  await fireEvent.click(screen.getByRole("tab", { name: /Automation/ }));
  await waitFor(() => expect(location.search).toBe("?panel=automation&focus=workflows"));
  expect(screen.getByRole("tab", { name: "Workflows", selected: true })).toBeVisible();
  expect(history.length).toBe(entries);
});

const dailySchedule = {
  schedule_id: "daily",
  kind: "session",
  workflow: null,
  prompt: "Report",
  enabled: true,
  delivery_target_kind: "bot",
  delivery_target_id: "a",
  delivery_topic_id: null,
  cron_expr: "0 9 * * *",
  device_timezone: "UTC",
  next_run_at: null,
} as Extract<import("../../src/api/types").Schedule, { kind: "session" }>;

test("automation scopes schedules, keeps filters text-only, and rolls back a failed toggle", async () => {
  attachments(["notes.md"]);
  history.replaceState({}, "", "/bots/a?panel=automation");
  const task = dailySchedule;
  vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([
    task,
    { ...task, schedule_id: "hidden", delivery_target_id: "b", prompt: "Wrong bot" },
    {
      ...task,
      schedule_id: "topic",
      delivery_topic_id: "one",
      topic_title: "Review",
      topic_status: "open",
      prompt: "Topic report",
    },
  ]);
  vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([]);
  const request = Promise.withResolvers<string>();
  const toggle = vi.spyOn(testDevice.api, "setScheduleEnabled").mockReturnValue(request.promise);
  render(BotChatPage, { botId: bot.bot_id });
  const control = await screen.findByRole("switch", { name: "Disable Report" });
  const filters = within(screen.getByRole("tablist", { name: "Automation" }));
  expect(filters.getAllByRole("tab").map((el) => el.textContent?.trim())).toEqual([
    "Schedules",
    "Triggers",
    "Workflows",
  ]);
  expect(screen.queryByText("Wrong bot")).toBeNull();
  expect(screen.queryByText(/^Deliver to /)).toBeNull();
  expect(filters.getByRole("tab", { name: "Schedules", selected: true })).toBeVisible();
  expect(await screen.findByText("Topic report")).toBeVisible();
  await fireEvent.click(control);
  expect(toggle).toHaveBeenCalledWith("daily", false);
  expect(control).toHaveAttribute("aria-checked", "false");
  expect(control).toBeDisabled();
  request.reject(new Error("Unavailable"));
  expect(await screen.findByRole("alert")).toHaveTextContent("Unavailable");
  expect(control).toHaveAttribute("aria-checked", "true");
  await fireEvent.click(filters.getByRole("tab", { name: "Triggers" }));
  expect(screen.queryByText("Report")).toBeNull();
  await fireEvent.click(filters.getByRole("tab", { name: "Schedules" }));
  await waitFor(() => expect(location.search).toBe("?panel=automation&focus=schedules"));
});

test("disabling a schedule keeps its position in the automation panel", async () => {
  attachments();
  history.replaceState({}, "", "/bots/a?panel=automation&focus=schedules");
  vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([]);
  const second = { ...dailySchedule, schedule_id: "weekly", prompt: "Summary" };
  vi.spyOn(testDevice.api, "listSchedules")
    .mockResolvedValueOnce([dailySchedule, second])
    .mockResolvedValue([{ ...dailySchedule, enabled: false }, second]);
  vi.spyOn(testDevice.api, "setScheduleEnabled").mockResolvedValue("daily");
  render(BotChatPage, { botId: bot.bot_id });
  const control = await screen.findByRole("switch", { name: "Disable Report" });
  expect(screen.getAllByRole("switch")[0]).toBe(control);
  await fireEvent.click(control);
  const updated = await screen.findByRole("switch", { name: "Enable Report" });
  await waitFor(() => expect(updated).toBeEnabled());
  expect(screen.getAllByRole("switch")[0]).toBe(updated);
});

test("disabling a trigger keeps its position in the automation panel", async () => {
  attachments();
  history.replaceState({}, "", "/bots/a?panel=automation&focus=triggers");
  vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([]);
  const first = {
    ...initialInput(),
    trigger_id: "cpu",
    name: "CPU",
    delivery_target_id: bot.bot_id,
    enabled: true,
  } as Trigger;
  const second = { ...first, trigger_id: "memory", name: "Memory" };
  const disabled = { ...first, enabled: false, disabled_reason: "manual" as const };
  vi.spyOn(testDevice.api, "listTriggers")
    .mockResolvedValueOnce([first, second])
    .mockResolvedValue([disabled, second]);
  vi.spyOn(testDevice.api, "setTriggerEnabled").mockResolvedValue(disabled);
  render(BotChatPage, { botId: bot.bot_id });
  const control = await screen.findByRole("switch", { name: "Disable CPU" });
  expect(screen.getAllByRole("switch")[0]).toBe(control);
  await fireEvent.click(control);
  const updated = await screen.findByRole("switch", { name: "Enable CPU" });
  expect(screen.getAllByRole("switch")[0]).toBe(updated);
});

test.each(["header", "empty state"])(
  "New trigger from the %s drafts in the current chat",
  async (entry) => {
    attachments();
    history.replaceState({}, "", "/bots/a?panel=automation&focus=triggers");
    vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([]);
    vi.spyOn(testDevice.api, "listTriggers").mockResolvedValue([]);
    vi.mocked(testDevice.api.listWorkflows).mockResolvedValue([workflowListItem]);
    render(BotChatPage, { botId: bot.bot_id });
    const panel = within(await screen.findByRole("tabpanel", { name: "Triggers" }));
    const button =
      entry === "header"
        ? screen.getByTitle(/^New trigger/)
        : await panel.findByRole("button", { name: "New" });
    await fireEvent.click(button);
    const composer = screen.getByRole("textbox");
    await waitFor(() => expect(composer).toHaveFocus());
    expect(composer).toHaveTextContent(en["automation.triggerDraft"].trim());
  },
);

test("an archived Bot shows history and restores the composer only after unarchiving", async () => {
  let archived = true;
  vi.spyOn(testDevice.api, "listBots").mockImplementation(async () => (archived ? [] : [bot]));
  vi.spyOn(testDevice.api, "getBotMessages").mockImplementation(async () => ({
    ...unansweredPage(firstUnanswered),
    bot: { ...bot, archived_at: archived ? "2026-11-21T00:00:00Z" : null },
  }));
  const restore = vi.spyOn(testDevice.api, "setBotArchived").mockImplementation(async () => {
    archived = false;
    return bot;
  });
  render(BotChatPage, { botId: bot.bot_id });
  const button = await screen.findByRole("button", { name: "Unarchive" });
  expect(await screen.findByText("Earlier message")).toBeInTheDocument();
  expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  await fireEvent.click(button);
  expect(restore).toHaveBeenCalledWith(bot.bot_id, false);
  expect(await screen.findByRole("textbox")).toBeInTheDocument();
});

test("copies and quotes a recent artifact without reopening its preview", async () => {
  vi.spyOn(window, "matchMedia").mockImplementation(
    (query) =>
      ({
        matches: query === "(min-width: 1024px)",
        addEventListener() {},
        removeEventListener() {},
      }) as MediaQueryList,
  );
  localStorage.clear();
  const writeText = vi.fn().mockResolvedValue(undefined);
  const original = navigator.clipboard;
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  try {
    attachments(["notes.md"]);
    vi.spyOn(testDevice.fileApi, "pathFileContent").mockResolvedValue(new Response("# notes"));
    render(BotChatPreviewHarness, { botId: bot.bot_id });
    await fireEvent.click(await screen.findByRole("button", { name: "Preview notes.md" }));
    const panel = await screen.findByRole("complementary");
    await within(panel).findByRole("heading", { name: "notes" });
    await fireEvent.click(within(panel).getByRole("button", { name: "Close file" }));
    const row = await within(panel).findByRole("button", { name: "Preview notes.md" });
    async function select(name: string) {
      await fireEvent.contextMenu(row);
      await fireEvent.click(await screen.findByRole("menuitem", { name }));
      await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
    }
    await select("Copy file name");
    await select("Copy file path");
    expect(writeText.mock.calls).toEqual([["notes.md"], ["/work/notes.md"]]);
    await select("Quote file");
    expect(await screen.findByRole("button", { name: /^Remove quote.*notes.md/ })).toBeVisible();
    expect(screen.queryByLabelText("File /work/notes.md")).toBeNull();
    await select("Locate message");
    await waitFor(() =>
      expect(document.querySelector('[data-bot-entry-id="bmsg-0"]')).toHaveAttribute(
        "data-highlighted",
      ),
    );
    expect(document.querySelector("[data-file-preview]")).toBeNull();
  } finally {
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: original });
  }
});
