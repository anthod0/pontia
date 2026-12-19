import { tick } from "svelte";
import "../shallowRouting";
vi.mock("../../src/device/hostContext", async (original) => ({
  ...(await original<typeof import("../../src/device/hostContext")>()),
  useDashboardHost: () => ({ activeDevice: { state: "online" } }),
}));
import { goto } from "$app/navigation";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEventBase from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { workflowDetail, workflowListItem } from "../workflowFixture";
import { testDevice } from "../deviceFixture";
import type {
  Bot,
  BotEntry,
  BotMessage,
  BotTopicListPage,
  BotTopicSummary,
  BotTopicMessagesPage,
} from "../../src/api/types";
import { openBotChatStream } from "../../src/services/botChatStream";
import { ApiError } from "../../src/api/errors";
import DesktopBotChatHarness from "./DesktopBotChatHarness.svelte";
import MobileBotChatHarness from "./MobileBotChatHarness.svelte";
import BotTopicTree from "../../src/components/bots/BotTopicTree.svelte";
import BotChatPage from "../../src/pages/BotChatPage.svelte";
import { uploadMessage } from "../../src/lib/uploads/message";
import { saveUploadRecord } from "../../src/lib/uploads/records";
import { VisibleObserver, mockFileInfo } from "../components/fileCardFixture";

const toast = vi.hoisted(() => ({
  error: vi.fn(),
  success: vi.fn(),
  warning: vi.fn(),
  dismiss: vi.fn(),
}));
vi.mock("svelte/motion", async (importOriginal) => ({
  ...(await importOriginal<typeof import("svelte/motion")>()),
  prefersReducedMotion: { current: true },
}));
vi.mock("svelte-sonner", () => ({ toast }));
vi.mock("../../src/services/botChatStream", () => ({ openBotChatStream: vi.fn(() => () => {}) }));

const bot: Bot = {
  bot_id: "quotes",
  name: "Helper Bot",
  description: null,
  avatar_shape: "classic",
  avatar_color: "blue",
  client_type: "pi",
  client_key: "default",
  model: "test",
  reasoning_effort: null,
};
const id = (n: number) => `bmsg_0193a000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const message = (n: number, kind: BotMessage["kind"], content: string): BotMessage => ({
  id: id(n),
  kind,
  content,
  status: "normal",
  created_at: new Date(n * 1000).toISOString(),
});
const reply = message(1, "bot_reply", "Renew the **certificate** first.");
/** A Bot reply with an attachments block. */
const attached = (n: number, ...names: string[]) =>
  message(
    n,
    "bot_reply",
    ["Files:", "", "```attachments", ...names.map((name) => `/work/${name}`), "```"].join("\n"),
  );
const file = attached(2, "checklist.md", "chart.png");

function serve(entries: BotEntry[], options: { older?: BotEntry[]; missing?: string[] } = {}) {
  return vi
    .spyOn(testDevice.api, "getBotMessages")
    .mockImplementation(async (_id, { before, around }) => {
      if (around !== undefined && options.missing?.includes(around))
        throw new ApiError("Bot timeline entry not found", "not_found", 404);
      const base = {
        bot,
        status: { kind: "idle" as const },
        file_link_session: { session_id: "s", workspace: "/work" },
        open_todo_count: 0,
        main_open_todo_count: 0,
        notice_session_id: "s",
        generation_notice: null,
      };
      if (around !== undefined) return { ...base, entries: [], next_before: null };
      if (before) return { ...base, entries: options.older ?? [], next_before: null };
      return { ...base, entries, next_before: options.older ? "older" : null };
    });
}

function sent() {
  return vi
    .spyOn(testDevice.api, "sendBotMessage")
    .mockImplementation(async (_bot, content) => message(99, "user_input", content));
}

// A message's menu offers Reply; a file's offers Quote file or Quote image.
async function quoteFromMenu(row: HTMLElement) {
  await fireEvent.contextMenu(row, { clientX: 10, clientY: 10 });
  await fireEvent.click(
    await screen.findByRole("menuitem", { name: /^(Reply|Quote file|Quote image)/ }),
  );
}

// jsdom cannot reliably place the caret in the editable paragraph by clicking it.
async function typeReply(text: string, composer?: HTMLElement) {
  const editor = composer ?? (await screen.findByRole("textbox"));
  editor.focus();
  const paragraph = editor.querySelector("p")!;
  document.getSelection()!.collapse(paragraph, paragraph.childNodes.length);
  await userEvent.keyboard(text);
}

// A tap reaches the button as a click whose pointer is a touch.
async function tap(element: Element) {
  await fireEvent(
    element,
    new PointerEvent("click", { bubbles: true, cancelable: true, pointerType: "touch" }),
  );
}

// The closing menu briefly leaves pointer-events: none on the body in jsdom.
const userEvent = userEventBase.setup({ pointerEventsCheck: 0 });
const rows = () => screen.getAllByRole("article");

beforeEach(() => {
  localStorage.clear();
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return this.getAttribute("role") === "log" ? 2000 : 56;
  });
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(56);
  // jsdom has no scrollIntoView; file cards scroll a quoted file into view.
  Element.prototype.scrollIntoView = vi.fn();
});
afterEach(() => {
  delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView;
  vi.restoreAllMocks();
  toast.error.mockReset();
  toast.success.mockReset();
});

test("sends a quoted Bot reply as a user_quote element before the typed text", async () => {
  serve([reply]);
  const send = sent();
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("certificate");
  await quoteFromMenu(rows()[0]);
  await typeReply("Who owns this?");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith(
      bot.bot_id,
      `<user_quote message_id="${id(1)}" speaker="Bot">Renew the **certificate** first.</user_quote>\nWho owns this?`,
    ),
  );
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: /^Remove quote/ })).not.toBeInTheDocument(),
  );
});

test("quotes one attached file with its message ID and path", async () => {
  serve([file]);
  const send = sent();
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText(/checklist/);
  // The reply text and each attached file are quotable.
  expect(rows()).toHaveLength(3);
  await quoteFromMenu(rows()[1]);
  await typeReply("Check it");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith(
      bot.bot_id,
      `<user_quote message_id="${file.id}" speaker="Bot" path="/work/checklist.md">checklist.md</user_quote>\nCheck it`,
    ),
  );
});

test("a second quote replaces the first", async () => {
  serve([reply, message(2, "bot_reply", "Second answer")]);
  const send = sent();
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("Second answer");
  await quoteFromMenu(rows()[0]);
  await quoteFromMenu(rows()[1]);
  expect(screen.getAllByRole("button", { name: /^Remove quote/ })).toHaveLength(1);
  await typeReply("ok");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(send).toHaveBeenCalledOnce());
  expect(send.mock.calls[0][1]).toBe(
    `<user_quote message_id="${id(2)}" speaker="Bot">Second answer</user_quote>\nok`,
  );
});

test.each(["Backspace", "deleteContentBackward"])(
  "removes the quote at the start with %s",
  async (key) => {
    serve([reply]);
    const send = sent();
    render(BotChatPage, { botId: bot.bot_id });
    await screen.findByText("certificate");
    await quoteFromMenu(rows()[0]);
    const editor = screen.getByRole("textbox");
    expect(screen.getByRole("button", { name: /^Remove quote/ })).toBeInTheDocument();
    await typeReply("Unquoted");
    document.getSelection()!.collapse(editor.querySelector("p"), 0);
    if (key === "Backspace") await fireEvent.keyDown(editor, { key });
    else
      await fireEvent(
        editor,
        new InputEvent("beforeinput", { bubbles: true, cancelable: true, inputType: key }),
      );
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: /^Remove quote/ })).not.toBeInTheDocument(),
    );
    await fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(bot.bot_id, "Unquoted"));
  },
);

test("keeps the pending quote after reopening the chat until it is removed", async () => {
  serve([reply]);
  const first = render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("certificate");
  await quoteFromMenu(rows()[0]);
  first.unmount();
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: /^Remove quote/ }));
  expect(screen.queryByRole("button", { name: /^Remove quote/ })).not.toBeInTheDocument();
});

test("cannot send a quote without text, even with an attachment", async () => {
  const scope = `quotes:${crypto.randomUUID()}`;
  vi.spyOn(testDevice.access, "uploadStorageScope").mockResolvedValue(scope);
  await saveUploadRecord({
    scope,
    draft: `bot:${bot.bot_id}`,
    key: crypto.randomUUID(),
    uploadId: "u1",
    name: "a.txt",
    size: 1,
    sha256: "a".repeat(64),
  });
  vi.spyOn(testDevice.uploads, "uploadRequest").mockResolvedValue({
    upload_id: "u1",
    name: "a.txt",
    size: 1,
    sha256: "a".repeat(64),
    offset: 1,
    completed: true,
    path: "/device/a.txt",
    created_at: "2026-11-18T00:00:00Z",
  });
  serve([reply]);
  const send = sent();
  render(BotChatPage, { botId: bot.bot_id });
  const submit = await screen.findByRole("button", { name: "Send" });
  await waitFor(() => expect(submit).toBeEnabled());
  await quoteFromMenu(rows()[0]);
  expect(submit).toBeDisabled();
  await userEvent.keyboard("{Enter}");
  expect(send).not.toHaveBeenCalled();
  await typeReply("x");
  await fireEvent.click(submit);
  await waitFor(() => expect(send).toHaveBeenCalledOnce());
  expect(send.mock.calls[0][1]).toMatch(
    /^<user_quote message_id=[^]*<\/user_quote>\n<user_uploads [^]*<\/user_uploads>\nx$/,
  );
});

test("restores a failed local message and quote through Edit", async () => {
  serve([reply]);
  vi.spyOn(testDevice.api, "sendBotMessage").mockRejectedValue(new Error("Offline"));
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("certificate");
  await quoteFromMenu(rows()[0]);
  await typeReply("hi");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  const failed = (await screen.findByText("Not sent")).closest<HTMLElement>("[data-bot-entry-id]")!;
  expect(toast.error).not.toHaveBeenCalled();
  expect(screen.queryByRole("button", { name: /^Remove quote/ })).toBeNull();
  await userEvent.click(within(failed).getByRole("button", { name: "Message actions" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: "Edit" }));
  expect(screen.getByRole("textbox")).toHaveTextContent("hi");
  expect(failed).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: /^Remove quote/ })).toBeInTheDocument();
});

function expectPendingMessage(entry: HTMLElement) {
  const row = entry.closest<HTMLElement>("[data-index]")!;
  expect(row.style.top).toMatch(/^\d+(\.\d+)?px$/);
  expect(row.style.transform).toBe("");
  const busy = entry.querySelector('[aria-busy="true"]');
  expect(busy).toBeInTheDocument();
  expect(busy?.className).not.toMatch(/opacity|duration-150/);
}

test("keeps both bubbles mounted across a serial POST and an early stream confirmation", async () => {
  serve([reply]);
  const first = Promise.withResolvers<BotMessage>();
  const second = Promise.withResolvers<BotMessage>();
  const send = sent().mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("certificate");
  const bubbles = [];
  for (const [body, status] of [
    ["first send", "Sending"],
    ["second send", "queued"],
  ]) {
    await typeReply(body);
    await fireEvent.click(screen.getByRole("button", { name: "Send" }));
    const bubble = (await screen.findByText(body)).closest<HTMLElement>("[data-bot-entry-id]")!;
    expectPendingMessage(bubble);
    expect(within(bubble).queryByRole("button", { name: "Message actions" })).toBeNull();
    const meta = bubble.querySelector<HTMLElement>("[data-bot-message-meta]")!;
    expect(meta).toHaveTextContent(status);
    expect(meta.querySelector("time")).toBeNull();
    bubbles.push(bubble);
  }
  expect(send).toHaveBeenCalledTimes(1);
  const one = message(2, "user_input", "first send");
  vi.mocked(openBotChatStream).mock.lastCall![2]({ type: "message", message: one });
  await waitFor(() => expect(bubbles[0]).toHaveAttribute("data-bot-entry-id", one.id));
  const meta = bubbles[0].querySelector<HTMLElement>("[data-bot-message-meta]")!;
  expect(meta.querySelector("time")).toHaveAttribute("datetime", one.created_at);
  expect(meta).not.toHaveTextContent("Sending");
  first.resolve(one);
  await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  const two = message(3, "user_input", "second send");
  second.resolve(two);
  await waitFor(() => expect(bubbles[1]).toHaveAttribute("data-bot-entry-id", two.id));
  expect(screen.getAllByText("first send")).toHaveLength(1);
});

test("keeps the quote clickable and its user message body literal", async () => {
  serve([
    message(
      3,
      "user_input",
      `<user_quote message_id="${id(1)}" speaker="Bot">Earlier</user_quote>\n> **Check** the [report](https://example.com/report)`,
    ),
  ]);
  render(BotChatPage, { botId: bot.bot_id });
  expect(
    await screen.findByRole("button", { name: /Quote from Helper Bot.*Earlier/ }),
  ).toBeVisible();
  expect(screen.queryByRole("link", { name: /report/ })).toBeNull();
  expect(screen.getByText("> **Check** the [report](https://example.com/report)")).toBeVisible();
});

test("copies the visible text of a user message", async () => {
  serve([
    message(
      3,
      "user_input",
      `<user_quote message_id="${id(1)}" speaker="Bot">x</user_quote>\nMy question`,
    ),
  ]);
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("My question");
  await fireEvent.contextMenu(rows()[0], { clientX: 10, clientY: 10 });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Copy" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("My question"));
});

test("keeps the browser menu for Shift+right-click and links", async () => {
  serve([message(1, "bot_reply", "See [docs](https://example.com).")]);
  render(BotChatPage, { botId: bot.bot_id });
  const link = await screen.findByRole("link", { name: /docs/ });
  expect(await fireEvent.contextMenu(link)).toBe(true);
  expect(await fireEvent.contextMenu(rows()[0], { shiftKey: true })).toBe(true);
  expect(screen.queryByRole("menu")).not.toBeInTheDocument();
});

test("jumps to a loaded quoted message and highlights it", async () => {
  serve([
    reply,
    message(
      2,
      "user_input",
      `<user_quote message_id="${id(1)}" speaker="Bot">Renew</user_quote>\nOK`,
    ),
  ]);
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: /^Quote from Helper Bot/ }));
  await waitFor(() =>
    expect(document.querySelector("[data-highlighted]")).toHaveAttribute(
      "data-bot-entry-id",
      id(1),
    ),
  );
});

test("loads older history to reach a quoted message", async () => {
  const older = message(1, "user_input", "An old question");
  const fetch = serve(
    [
      message(
        5,
        "user_input",
        `<user_quote message_id="${id(1)}" speaker="User">An old question</user_quote>\nAgain`,
      ),
    ],
    { older: [older] },
  );
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: /^Quote from You/ }));
  await waitFor(() =>
    expect(document.querySelector("[data-highlighted]")).toHaveAttribute(
      "data-bot-entry-id",
      id(1),
    ),
  );
  expect(fetch).toHaveBeenCalledWith(
    bot.bot_id,
    expect.objectContaining({ before: "older" }),
    expect.anything(),
  );
});

test("reports a quoted message that no longer exists and stops offering the jump", async () => {
  vi.spyOn(testDevice.api, "getBotMessageContext").mockRejectedValue(
    new ApiError("Bot message not found", "not_found", 404),
  );
  serve(
    [
      message(
        5,
        "user_input",
        `<user_quote message_id="${id(1)}" speaker="Bot">gone</user_quote>\nStill?`,
      ),
    ],
    { missing: [id(1)] },
  );
  render(BotChatPage, { botId: bot.bot_id });
  const jump = await screen.findByRole("button", { name: /^Quote from Helper Bot/ });
  await fireEvent.click(jump);
  await waitFor(() => expect(toast.error).toHaveBeenCalledOnce());
  expect(jump).toBeDisabled();
  expect(document.querySelector("[data-highlighted]")).toBeNull();
});

test("opens the message menu from the keyboard and quotes with R", async () => {
  serve([reply]);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("certificate");
  const row = rows()[0];
  row.focus();
  await userEvent.keyboard("r");
  expect(screen.getByRole("button", { name: /^Remove quote/ })).toBeInTheDocument();
  await waitFor(() => expect(screen.getByRole("textbox")).toHaveFocus());
  row.focus();
  await userEvent.keyboard("{Shift>}{F10}{/Shift}");
  expect(within(await screen.findByRole("menu")).getAllByRole("menuitem").length).toBeGreaterThan(
    0,
  );
});

async function openImageGallery(archived = false) {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  mockFileInfo();
  vi.spyOn(testDevice.previews, "imageUrl").mockImplementation(async (_, path) => `blob:${path}`);
  const gallery = attached(2, "first.png", "second.png");
  serve([gallery]);
  if (archived) {
    await goto("/dashboard/bots/quotes?topic=btop_1");
    vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
      topic: { ...renewalTopic, status: "archived" },
      root_message: reply,
      entries: [gallery],
      next_before: null,
    });
  }
  render(BotChatPage, { botId: bot.bot_id });
  const enlarge = await screen.findByRole("button", { name: "Enlarge first.png" });
  if (!archived) await typeReply("Keep this");
  await fireEvent.click(enlarge);
  vi.unstubAllGlobals();
  return within(await screen.findByRole("dialog"));
}

test("the lightbox quotes the current image and restores focus with the draft intact", async () => {
  const send = sent();
  const viewer = await openImageGallery();
  await fireEvent.click(viewer.getByRole("button", { name: "Next image" }));
  const image = viewer.getByAltText("second.png") as HTMLImageElement;
  expect(viewer.queryByRole("button", { name: "Quote image" })).toBeNull();
  image.decode = vi.fn().mockResolvedValue(undefined);
  await fireEvent.load(image);
  await fireEvent.click(await viewer.findByRole("button", { name: "Quote image" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(screen.getByRole("textbox")).toHaveFocus());
  expect(screen.getByRole("textbox")).toHaveTextContent("Keep this");
  expect(screen.getByRole("button", { name: /^Remove quote/ })).toBeInTheDocument();
  expect(send).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith(
      bot.bot_id,
      `<user_quote message_id="${id(2)}" speaker="Bot" path="/work/second.png">second.png</user_quote>\nKeep this`,
    ),
  );
});

test("an archived topic hides the lightbox quote action", async () => {
  const viewer = await openImageGallery(true);
  const image = viewer.getByAltText("first.png") as HTMLImageElement;
  image.decode = vi.fn().mockResolvedValue(undefined);
  await fireEvent.load(image);
  await waitFor(() => expect(image).not.toHaveClass("pcl__img--pending"));
  expect(viewer.queryByRole("button", { name: "Quote image" })).toBeNull();
});

test("the lightbox hides the quote action when the next image fails", async () => {
  const viewer = await openImageGallery();
  const image = viewer.getByAltText("first.png") as HTMLImageElement;
  image.decode = vi.fn().mockResolvedValue(undefined);
  await fireEvent.load(image);
  await viewer.findByRole("button", { name: "Quote image" });
  await fireEvent.click(viewer.getByRole("button", { name: "Next image" }));
  await fireEvent.error(viewer.getByAltText("second.png"));
  expect(viewer.queryByRole("button", { name: "Quote image" })).toBeNull();
});

test("quotes one image from its menu, shows its thumbnail, and jumps back to it", async () => {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  mockFileInfo();
  vi.spyOn(testDevice.previews, "imageUrl").mockResolvedValue("blob:chart");
  const quoted = message(
    3,
    "user_input",
    `<user_quote message_id="${file.id}" speaker="Bot" path="/work/chart.png">chart.png</user_quote>\nBigger`,
  );
  serve([file, quoted]);
  render(BotChatPage, { botId: bot.bot_id });
  const image = await screen.findByRole("img", { name: "chart.png" });
  await fireEvent.contextMenu(image, { clientX: 10, clientY: 10 });
  const menu = await screen.findByRole("menu");
  expect(within(menu).getByText("chart.png")).toBeInTheDocument();
  expect(within(menu).getByRole("menuitem", { name: "Download" })).toBeInTheDocument();
  await fireEvent.click(within(menu).getByRole("menuitem", { name: /Quote image/ }));
  const pending = document.querySelector("[data-bot-pending-quote]")!;
  const jump = screen.getByRole("button", { name: /^Quote from Helper Bot: chart\.png/ });
  for (const bar of [pending, jump]) {
    const thumbnail = bar.querySelector("[data-quote-thumbnail]");
    expect(thumbnail).toHaveAttribute("src", "blob:chart");
    expect(thumbnail?.parentElement).toHaveClass(
      "relative",
      "size-5",
      "shrink-0",
      "overflow-hidden",
    );
    expect(thumbnail).toHaveClass("absolute", "size-full", "object-cover");
  }
  await fireEvent.click(jump);
  // A mixed card is a list; the quoted row is ringed.
  await waitFor(() =>
    expect(document.querySelector('[data-shared-file="/work/chart.png"]')!.className).toContain(
      "ring-2",
    ),
  );
  vi.unstubAllGlobals();
});

test("a touch long press keeps the native text selection instead of opening the menu", async () => {
  serve([reply]);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("certificate");
  await fireEvent.pointerDown(rows()[0], { pointerType: "touch" });
  expect(await fireEvent.contextMenu(rows()[0])).toBe(true);
  expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

test.each(["mouse", "touch"])("copies the selected file path from the %s menu", async (pointer) => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  serve([attached(2, "draft/report.md", "final copy/report.md")]);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findAllByRole("button", { name: "Download report.md" });
  const file = document.querySelector<HTMLElement>(
    '[data-bot-file-path="/work/final copy/report.md"]',
  )!;
  const button = within(file).getByRole("button", { name: "Message actions" });
  if (pointer === "touch") await tap(button);
  else await userEvent.click(button);
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Copy file path" }));
  expect(writeText).toHaveBeenCalledWith("/work/final copy/report.md");
  await waitFor(() => expect(toast.success).toHaveBeenCalledOnce());
});

test("the message actions button opens the touch menu to reply to the whole message", async () => {
  serve([reply, file]);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("certificate");
  const replyMenu = screen.getAllByRole("button", { name: "Message actions" })[0];
  const fileRow = document.querySelector<HTMLElement>('[data-bot-file-path="/work/checklist.md"]')!;
  await tap(within(fileRow).getByRole("button", { name: "Message actions" }));
  const sheet = within(await screen.findByRole("dialog"));
  await fireEvent.click(sheet.getByRole("menuitem", { name: /Quote file/ }));
  await screen.findByRole("button", { name: /^Remove quote.*checklist/ });
  await tap(replyMenu);
  const replySheet = within(await screen.findByRole("dialog"));
  await fireEvent.click(replySheet.getByRole("menuitem", { name: "Reply" }));
  await screen.findByRole("button", { name: /^Remove quote.*certificate/ });
});

test("with a mouse, the message actions button opens the same menu as a right-click", async () => {
  serve([reply]);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText("certificate");
  const button = screen.getByRole("button", { name: "Message actions" });
  expect(button).toHaveClass("opacity-0", "group-hover/entry:opacity-100");
  expect(button).not.toHaveAttribute("aria-expanded");
  await userEvent.click(button);
  const menu = await screen.findByRole("menu");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(within(menu).getByRole("menuitem", { name: "Mark as todo" })).toBeVisible();
  // The button stays visible while its menu is open.
  expect(button).toHaveAttribute("aria-expanded", "true");
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(button).toHaveFocus());
  expect(button).not.toHaveAttribute("aria-expanded");
  await userEvent.click(button);
  await fireEvent.click(await screen.findByRole("menuitem", { name: /Reply/ }));
  await screen.findByRole("button", { name: /^Remove quote.*certificate/ });
});

test("quotes a native touch selection from the floating bar", async () => {
  serve([reply]);
  const send = sent();
  vi.spyOn(Range.prototype, "getBoundingClientRect").mockReturnValue(
    DOMRect.fromRect({ x: 10, y: 10, width: 50 }),
  );
  render(BotChatPage, { botId: bot.bot_id });
  const word = await screen.findByText("certificate");
  await fireEvent.pointerDown(word, { pointerType: "touch" });
  const range = document.createRange();
  range.selectNodeContents(word);
  document.getSelection()!.removeAllRanges();
  document.getSelection()!.addRange(range);
  await fireEvent.pointerCancel(word, { pointerType: "touch" });
  const bar = within(await screen.findByRole("toolbar"));
  expect(bar.queryByRole("button", { name: /Copy/ })).not.toBeInTheDocument();
  await fireEvent.click(bar.getByRole("button", { name: /Quote/ }));
  await typeReply("Why?");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith(
      bot.bot_id,
      expect.stringMatching(
        /^<user_quote message_id="[^"]+" speaker="Bot"[^>]*>certificate<\/user_quote>\nWhy\?$/,
      ),
    ),
  );
});

test.each([false, true])(
  "touch actions quote the selected image from a batch (mosaic: %s)",
  async (mosaic) => {
    vi.stubGlobal("IntersectionObserver", VisibleObserver);
    mockFileInfo();
    const images = Array.from({ length: 7 }, (_, n) => `image-${n}.png`);
    const share = attached(2, ...(mosaic ? images : ["checklist.md", ...images]));
    serve([share]);
    const send = sent();
    render(BotChatPage, { botId: bot.bot_id });
    await fireEvent.click(
      await screen.findByRole("button", { name: mosaic ? /more images/ : /Show .* more/ }),
    );
    const selected = images[6];
    const row = document.querySelector(`[data-bot-file-path="/work/${selected}"]`)! as HTMLElement;
    await tap(within(row).getByRole("button", { name: "Message actions" }));
    const sheet = within(await screen.findByRole("dialog"));
    await fireEvent.click(sheet.getByRole("menuitem", { name: /Quote image/ }));
    await typeReply("This one");
    await fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() =>
      expect(send).toHaveBeenCalledWith(
        bot.bot_id,
        `<user_quote message_id="${share.id}" speaker="Bot" path="/work/${selected}">${selected}</user_quote>\nThis one`,
      ),
    );
  },
);

test.each([false, true])(
  "previews and sends the same capped quote (restored draft: %s)",
  async (restore) => {
    const original = "中".repeat(1999) + "😀x";
    const expected = "中".repeat(1999) + "😀…";
    const entries: BotEntry[] = [message(1, "bot_reply", original)];
    serve(entries);
    const send = sent().mockImplementation(async (_bot, content) => {
      const result = message(99, "user_input", content);
      entries.push(result);
      return result;
    });
    if (restore) {
      localStorage.setItem(
        `pontia:bot-quote:v2:${JSON.stringify([testDevice.id, bot.bot_id])}`,
        JSON.stringify({
          kind: "message",
          messageId: id(1),
          speaker: "Bot",
          text: original,
          excerpt: false,
        }),
      );
    }
    render(BotChatPage, { botId: bot.bot_id });
    await screen.findByText(original);
    if (!restore) await quoteFromMenu(rows()[0]);
    const pending = document.querySelector("[data-bot-pending-quote]")!;
    expect(pending).toHaveTextContent(expected);
    await typeReply("Explain");
    await fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() =>
      expect(send).toHaveBeenCalledWith(
        bot.bot_id,
        `<user_quote message_id="${id(1)}" speaker="Bot" excerpt="true">${expected}</user_quote>\nExplain`,
      ),
    );
    const sentQuote = await screen.findByRole("button", {
      name: `Quote from Helper Bot: ${expected}`,
    });
    expect(within(sentQuote).getByText(bot.name)).toBeVisible();
    expect(within(sentQuote).getByText(expected)).toBeVisible();
  },
);

test("opens context from the message menu and locates an earlier linked message", async () => {
  const first = { ...reply, content: "Renew the [certificate](/notes.md) first." };
  const latest = message(5, "user_input", "Proceed");
  const pages = serve([latest], { older: [first] });
  const context = vi.spyOn(testDevice.api, "getBotMessageContext").mockResolvedValue({
    messages: [first, latest],
    truncated: false,
  });
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.contextMenu(await screen.findByText("Proceed"), { clientX: 10, clientY: 10 });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "View context" }));
  const panel = await screen.findByRole("complementary");
  const linked = panel.querySelector(`[data-context-message="${first.id}"]`)!;
  await within(linked).findByText("certificate");
  expect(context).toHaveBeenCalledWith(bot.bot_id, latest.id, expect.any(AbortSignal));
  expect(Object.fromEntries(new URLSearchParams(location.search))).toEqual({
    panel: "context",
    context: latest.id,
  });
  expect(linked.querySelector("time")).toHaveAttribute("datetime", first.created_at);
  await fireEvent.click(
    within(linked).getByRole("button", {
      name: /Show Helper Bot's message .* in chat/,
    }),
  );
  await waitFor(() =>
    expect(document.querySelector(`[data-bot-entry-id="${first.id}"]`)).toHaveAttribute(
      "data-highlighted",
    ),
  );
  expect(pages.mock.calls.some(([, page]) => page.before === "older")).toBe(true);
});

test("renders context messages as Markdown without dropping content", async () => {
  const ending = "This final sentence must stay visible.";
  const first = { ...reply, content: `Checked:\n\n- ${"long ".repeat(500)}\n\n${ending}` };
  const latest = message(5, "user_input", "Proceed");
  serve([first, latest]);
  vi.spyOn(testDevice.api, "getBotMessageContext").mockResolvedValue({
    messages: [first, latest],
    truncated: false,
  });
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.contextMenu(await screen.findByText("Proceed"), { clientX: 10, clientY: 10 });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "View context" }));
  const panel = await screen.findByRole("complementary");
  const item = panel.querySelector(`[data-context-message="${first.id}"]`)!;
  await within(item).findByText(ending);
  expect(item).toHaveTextContent("Checked:");
  expect(item).toHaveTextContent(ending);
  expect(item.querySelector("ul li")).toHaveTextContent("long long long");
});

const todo = {
  ...reply,
  todo: { state: "open" as const, by: "bot" as const, at: "2026-11-21T08:00:00Z" },
};
const quotedTodo = (text: string) =>
  `<user_quote message_id="${reply.id}" speaker="Bot">${reply.content}</user_quote>\n${text}`;

async function openTodos(expand = false) {
  vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({
    open: [todo],
    recently_resolved: [],
  });
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Todo" }));
  const item = (await within(screen.getByRole("complementary")).findAllByRole("article"))[0];
  if (expand) await fireEvent.click(within(item).getByRole("button", { name: /Renew/ }));
  return within(item);
}

async function openBookmark(message = reply) {
  const saved = { ...message, bookmarked_at: reply.created_at };
  serve([saved]);
  vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({ open: [], recently_resolved: [] });
  vi.spyOn(testDevice.api, "getBotBookmarks").mockResolvedValue([saved]);
  history.replaceState({}, "", `/bots/${bot.bot_id}?panel=todo&list=bookmarks`);
  render(BotChatPage, { botId: bot.bot_id });
  return within(await within(await screen.findByRole("complementary")).findByRole("article"));
}

test.each(["todo", "bookmarks"])("expands at most one message in the %s panel", async (list) => {
  const second = message(2, "bot_reply", "Review the release notes");
  serve([todo, second]);
  vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({
    open: [todo],
    recently_resolved: [{ ...second, todo: { state: "done", by: "user", at: second.created_at } }],
  });
  vi.spyOn(testDevice.api, "getBotBookmarks").mockResolvedValue(
    [todo, second].map((item) => ({ ...item, bookmarked_at: item.created_at })),
  );
  history.replaceState({}, "", `/bots/${bot.bot_id}?panel=todo&list=${list}`);
  render(BotChatPage, { botId: bot.bot_id });
  const panel = within(await screen.findByRole("complementary"));
  if (list === "todo")
    await fireEvent.click(await panel.findByRole("button", { name: "Resolved 1" }));

  const [first, next] = await panel.findAllByRole("article");
  await fireEvent.click(within(first).getByRole("button", { name: "Show more" }));
  expect(within(first).getByRole("textbox")).toBeVisible();
  await fireEvent.click(within(next).getByRole("button", { name: "Show more" }));
  expect(within(first).getByRole("button", { name: "Show more" })).toBeVisible();
  expect(within(next).getByRole("textbox")).toBeVisible();
  await fireEvent.click(within(next).getAllByRole("button", { name: "Show less" })[1]);
  expect(panel.queryByRole("textbox")).toBeNull();
});

test("keeps an inline bookmark reply across collapse and sends it as a quote", async () => {
  const item = await openBookmark();
  const send = sent();
  await fireEvent.click(item.getByRole("button", { name: "Show more" }));
  await userEvent.type(item.getByRole("textbox"), "Approved");
  await fireEvent.click(item.getAllByRole("button", { name: "Show less" })[1]);
  await fireEvent.click(item.getByRole("button", { name: "Show more" }));
  await userEvent.type(item.getByRole("textbox"), "{Enter}");
  await waitFor(() => expect(send).toHaveBeenCalledWith(bot.bot_id, quotedTodo("Approved")));
});

test.each([
  ["a plain bookmark", reply],
  ["a bookmarked open todo", todo],
] as const)("removes %s from the card without changing todo state", async (_, message) => {
  const item = await openBookmark(message);
  const change = vi.spyOn(testDevice.api, "setBotTodo");
  const unbookmark = vi.spyOn(testDevice.api, "setBotBookmark").mockResolvedValue(message);
  expect(item.queryByRole("button", { name: "Mark done" })).toBeNull();
  await fireEvent.click(item.getByRole("button", { name: "Remove bookmark" }));
  expect(unbookmark).toHaveBeenCalledWith(bot.bot_id, message.id, false);
  expect(change).not.toHaveBeenCalled();
});

test("marks a bookmark as a todo and removes the bookmark from the menu", async () => {
  const item = await openBookmark();
  const change = vi.spyOn(testDevice.api, "setBotTodo").mockResolvedValue(todo);
  const unbookmark = vi.spyOn(testDevice.api, "setBotBookmark").mockResolvedValue(reply);
  vi.mocked(testDevice.api.getBotBookmarks).mockResolvedValue([
    { ...todo, bookmarked_at: todo.created_at },
  ]);
  await fireEvent.click(item.getByRole("button", { name: "Show more" }));
  await userEvent.click(item.getByRole("button", { name: "More actions" }));
  await fireEvent.click(
    within(await screen.findByRole("menu", { hidden: true })).getByText("Mark as todo"),
  );
  expect(change).toHaveBeenCalledWith(bot.bot_id, reply.id, true);
  expect(await item.findByRole("button", { name: "Remove bookmark" })).toBeVisible();
  expect(unbookmark).not.toHaveBeenCalled();
  await userEvent.click(item.getByRole("button", { name: "More actions" }));
  await fireEvent.click(
    within(await screen.findByRole("menu", { hidden: true })).getByText("Remove bookmark"),
  );
  expect(unbookmark).toHaveBeenCalledWith(bot.bot_id, reply.id, false);
});

test("expands a todo from its summary and collapses it from the same header", async () => {
  serve([todo]);
  const item = await openTodos();
  const summary = item.getByRole("button", { name: /Renew/, expanded: false });
  const done = item.getByRole("button", { name: "Mark done" });
  const locate = item.getByRole("button", { name: /Show Helper Bot's message .* in chat/ });
  const expand = item.getByRole("button", { name: "Show more", expanded: false });
  expect(item.getAllByRole("button")).toEqual([done, summary, locate, expand]);
  expect(locate).toHaveTextContent("Show");
  await fireEvent.click(summary);
  expect(item.queryByRole("button", { name: "Show more" })).toBeNull();
  const [collapse, footer] = item.getAllByRole("button", { name: "Show less", expanded: true });
  const row = collapse.closest("article")!;
  const scroll = vi.spyOn(row, "scrollIntoView");
  expect(item.getByRole("button", { name: /Show Helper Bot's message .* in chat/ })).toBe(locate);
  expect(collapse).toBe(summary);
  expect(collapse).toHaveClass("cursor-pointer");
  expect(collapse).toHaveAttribute("title", "Show less");
  expect(
    collapse.compareDocumentPosition(item.getByText("certificate")) &
      Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(item.getByRole("button", { name: "Mark done" })).toBe(done);
  await fireEvent.click(item.getByText("certificate"));
  expect(footer).toBeVisible();
  await fireEvent.click(footer);
  expect(summary).toHaveFocus();
  expect(scroll).toHaveBeenCalledWith({ block: "nearest" });
  expect(summary).toHaveAttribute("aria-expanded", "false");
  expect(footer).not.toBeVisible();
  await fireEvent.click(item.getByRole("button", { name: "Show more" }));
  expect(summary).toHaveAttribute("aria-expanded", "true");
  expect(locate).toHaveTextContent("Show");
});

test("quotes an expanded todo through the overflow menu", async () => {
  serve([todo]);
  const item = await openTodos(true);
  item.getByRole("button", { name: "More actions" }).focus();
  await userEvent.keyboard("{ArrowDown}");
  const menu = within(await screen.findByRole("menu", { hidden: true }));
  expect(menu.getAllByRole("menuitem", { hidden: true }).map((item) => item.textContent)).toEqual([
    "Context",
    "Copy",
    "Quote",
  ]);
  await fireEvent.click(menu.getByText("Quote"));
  expect(await screen.findByRole("button", { name: /^Remove quote/ })).toBeVisible();
});

test("dates a todo and its closing time in the todo panel", async () => {
  const at = "2026-11-21T08:00:00.000Z";
  vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({
    open: [todo],
    recently_resolved: [{ ...reply, id: id(3), todo: { state: "done", by: "bot", at } }],
  });
  serve([todo]);
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Todo" }));
  const panel = within(screen.getByRole("complementary"));
  const [open] = await panel.findAllByRole("article");
  expect(open.querySelector("time")).toHaveAttribute("datetime", todo.created_at);
  await fireEvent.click(panel.getByRole("button", { name: "Resolved 1" }));
  const reopen = panel.getByRole("button", { name: "Undo completion" });
  const done = reopen.closest("article")!;
  expect(done.querySelector("time:last-child")).toHaveAttribute("datetime", at);
  expect(panel.getByRole("heading", { name: /Nov 21/ })).toBeVisible();
  const mark = vi.spyOn(testDevice.api, "setBotTodo").mockResolvedValue(todo);
  await fireEvent.click(reopen);
  await waitFor(() => expect(mark).toHaveBeenCalledWith(bot.bot_id, id(3), true));
});

test("ignoring a todo resolves it like marking it done", async () => {
  serve([todo]);
  const change = vi.spyOn(testDevice.api, "setBotTodo").mockResolvedValue({
    ...todo,
    todo: { state: "done", by: "user", at: new Date().toISOString() },
  });
  const item = await openTodos();
  const markDone = item.getByRole("button", { name: "Mark done" });
  await fireEvent.click(markDone);
  await waitFor(() => expect(change).toHaveBeenCalledWith(bot.bot_id, todo.id, false));
  await waitFor(() =>
    expect(toast.success).toHaveBeenCalledWith(
      "Marked as done",
      expect.objectContaining({ action: expect.objectContaining({ label: "Undo" }) }),
    ),
  );
});

test("ignores an open todo from its message menu", async () => {
  serve([todo]);
  const change = vi.spyOn(testDevice.api, "setBotTodo").mockResolvedValue({
    ...todo,
    todo: { state: "done", by: "user", at: new Date().toISOString() },
  });
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.contextMenu(await screen.findByText("certificate"), { clientX: 10, clientY: 10 });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Mark done" }));
  await waitFor(() => expect(change).toHaveBeenCalledWith(bot.bot_id, todo.id, false));
  await waitFor(() =>
    expect(toast.success).toHaveBeenCalledWith(
      "Marked as done",
      expect.objectContaining({ action: expect.objectContaining({ label: "Undo" }) }),
    ),
  );
});

test("opens an outstanding todo from the feed and quotes it into the composer", async () => {
  serve([todo]);
  const send = sent();
  const item = await openTodos(true);
  item.getByRole("button", { name: "More actions" }).focus();
  await userEvent.keyboard("{ArrowDown}");
  const menu = within(await screen.findByRole("menu", { hidden: true }));
  await fireEvent.click(menu.getByText("Quote"));
  const textbox = screen.getByRole("textbox", { name: /^Message/ });
  await waitFor(() => expect(textbox).toHaveFocus());
  await typeReply("Approved", textbox);
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(send).toHaveBeenCalledWith(bot.bot_id, quotedTodo("Approved")));
});

test("replies to a todo inline with the same request as quoting it, leaving the composer alone", async () => {
  serve([todo, message(2, "bot_reply", "Other answer")]);
  const send = sent();
  const item = await openTodos(true);
  await quoteFromMenu(screen.getByText("Other answer"));
  const composer = () =>
    within(screen.getByRole("region", { name: bot.name })).getByRole("textbox");
  await typeReply("Composer draft", composer());

  const box = item.getByRole("textbox", { name: "Reply" });
  await userEvent.type(box, "Approved{Enter}");
  await waitFor(() => expect(send).toHaveBeenCalledWith(bot.bot_id, quotedTodo("Approved")));
  await waitFor(() => expect(item.getByRole("textbox")).toHaveValue(""));

  expect(composer()).toHaveTextContent("Composer draft");
  expect(screen.getByRole("button", { name: /^Remove quote: Other answer/ })).toBeInTheDocument();
});

test("keeps a replied-to todo open until it is explicitly marked done", async () => {
  serve([todo]);
  const send = sent();
  const done: BotMessage = {
    ...todo,
    todo: { state: "done", by: "user", at: todo.created_at },
  };
  const change = vi.spyOn(testDevice.api, "setBotTodo").mockResolvedValue(done);
  const item = await openTodos(true);
  await userEvent.type(item.getByRole("textbox"), "Approved{Enter}");
  await waitFor(() => expect(send).toHaveBeenCalledWith(bot.bot_id, quotedTodo("Approved")));
  await waitFor(() => expect(item.getByRole("textbox")).toHaveValue(""));
  expect(change).not.toHaveBeenCalled();

  vi.mocked(testDevice.api.getBotTodos).mockResolvedValue({ open: [], recently_resolved: [done] });
  await fireEvent.click(item.getByRole("button", { name: "Mark done" }));
  expect(change).toHaveBeenCalledWith(bot.bot_id, todo.id, false);
  const [, , update] = vi.mocked(openBotChatStream).mock.lastCall!;
  update({ type: "message", message: done });
  const panel = within(screen.getByRole("complementary"));
  expect(await panel.findByRole("tab", { name: "Todo 0" })).toBeVisible();
  await fireEvent.click(panel.getByRole("button", { name: "Resolved 1" }));
  expect(await panel.findByText(/Resolved by you/)).toBeVisible();
});

test("reconciles an optimistic todo reply with the stream before the POST returns", async () => {
  serve([todo]);
  const request = Promise.withResolvers<BotMessage>();
  const send = sent().mockReturnValueOnce(request.promise);
  const item = await openTodos(true);
  const box = item.getByRole("textbox", { name: "Reply" });
  await userEvent.type(box, "Approved{Enter}");
  expect(box).toHaveValue("");
  expect(box).not.toHaveAttribute("readonly");
  const bubble = (await screen.findByText("Approved")).closest<HTMLElement>("[data-bot-entry-id]")!;
  expectPendingMessage(bubble);
  expect(bubble).toHaveTextContent("Sending");
  await userEvent.type(box, "Next draft");
  const saved = message(99, "user_input", quotedTodo("Approved"));
  vi.mocked(openBotChatStream).mock.lastCall![2]({ type: "message", message: saved });
  await waitFor(() => expect(bubble).toHaveAttribute("data-bot-entry-id", saved.id));
  request.resolve(saved);
  await request.promise;
  await tick();
  expect(send).toHaveBeenCalledOnce();
  expect(screen.getAllByText("Approved")).toHaveLength(1);
  expect(bubble).not.toHaveTextContent("Sending");
  expect(box).toHaveValue("Next draft");
});

test("retries a failed sidebar reply from the feed without disturbing the next draft", async () => {
  serve([todo]);
  const request = Promise.withResolvers<BotMessage>();
  const send = sent().mockReturnValueOnce(request.promise);
  const item = await openTodos(true);
  const box = item.getByRole("textbox", { name: "Reply" });
  await userEvent.type(box, "Approved");
  await fireEvent.click(item.getByRole("button", { name: "Send" }));
  expect(box).toHaveValue("");
  await userEvent.type(box, "Next draft");
  request.reject(new Error("offline"));
  const failed = (await screen.findByText("Not sent")).closest<HTMLElement>("[data-bot-entry-id]")!;
  expect(toast.error).not.toHaveBeenCalled();
  expect(box).toHaveValue("Next draft");
  await fireEvent.click(within(failed).getByRole("button", { name: /resend/i }));
  await waitFor(() => expect(failed).toHaveAttribute("data-bot-entry-id", id(99)));
  expect(send.mock.calls.map(([, content]) => content)).toEqual([
    quotedTodo("Approved"),
    quotedTodo("Approved"),
  ]);
  expect(screen.queryByText("Not sent")).toBeNull();
  expect(box).toHaveValue("Next draft");
  box.focus();
  await userEvent.keyboard("{Escape}");
  expect(box).toHaveValue("");
  expect(box).not.toHaveFocus();

  await userEvent.type(box, "Discard this too{Escape}");
  expect(box).toHaveValue("");
  expect(box).not.toHaveFocus();
  expect(send).toHaveBeenCalledTimes(2);
});

test("Enter reviews a typed secret in a desktop todo reply before sending", async () => {
  serve([todo]);
  vi.spyOn(testDevice.api, "listSecrets").mockResolvedValue({ secrets: [], next_cursor: null });
  const send = sent();
  const item = await openTodos(true);
  const input = item.getByRole("textbox", { name: "Reply" });
  const key = "sk-0123456789abcdefghijkl";
  await fireEvent.input(input, { target: { value: key } });
  await fireEvent.keyDown(input, { key: "Enter" });
  expect(await screen.findByLabelText("Value", { exact: true })).toHaveValue(key);
  expect(send).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: "Keep original text" }));
  await fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(send).toHaveBeenCalledWith(bot.bot_id, quotedTodo(key)));
});

test("keeps the inline draft when a todo is collapsed and reopened", async () => {
  serve([todo]);
  const item = await openTodos(true);
  await userEvent.type(item.getByRole("textbox", { name: "Reply" }), "Not yet");
  await fireEvent.click(item.getAllByRole("button", { name: "Show less" })[1]);
  await fireEvent.click(item.getByRole("button", { name: /Renew/ }));
  expect(item.getByRole("textbox", { name: "Reply" })).toHaveValue("Not yet");
});

test("sends a multiline todo reply with the inline send button", async () => {
  serve([todo]);
  const send = sent();
  const item = await openTodos(true);
  const box = item.getByRole("textbox", { name: "Reply" });
  await userEvent.type(box, "Approved{Shift>}{Enter}{/Shift}Thanks");
  expect(send).not.toHaveBeenCalled();
  await userEvent.click(item.getByRole("button", { name: "Send" }));
  await waitFor(() =>
    expect(send).toHaveBeenCalledWith(bot.bot_id, quotedTodo("Approved\nThanks")),
  );
  await waitFor(() => expect(box).toHaveValue(""));
});

test("a reply with only attachments keeps its message menu", async () => {
  const only = message(2, "bot_reply", "```attachments\n/work/report.pdf\n```");
  serve([only]);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByRole("button", { name: "Download report.pdf" });
  const buttons = screen.getAllByRole("button", { name: "Message actions" });
  await userEvent.click(buttons.at(-1)!);
  const menu = await screen.findByRole("menu");
  const mark = vi
    .spyOn(testDevice.api, "setBotTodo")
    .mockResolvedValue({ ...only, todo: todo.todo });
  await fireEvent.click(within(menu).getByRole("menuitem", { name: "Mark as todo" }));
  await waitFor(() => expect(mark).toHaveBeenCalledWith(bot.bot_id, only.id, true));
});

test("a file's message menu button looks the same as its download button", async () => {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  mockFileInfo();
  vi.spyOn(testDevice.previews, "imageUrl").mockImplementation(
    async (_session, path) => `blob:${path}`,
  );
  serve([attached(2, "report.pdf"), attached(3, "a.txt", "b.txt"), attached(4, "x.png", "y.png")]);
  render(BotChatPage, { botId: bot.bot_id });
  const actions = async (name: string) => {
    const download = await screen.findByRole("button", { name: `Download ${name}` });
    const file = download.closest<HTMLElement>("[data-bot-file-path]")!;
    return { download, menu: within(file).getByRole("button", { name: "Message actions" }) };
  };
  for (const name of ["report.pdf", "a.txt", "x.png"]) {
    const { download, menu } = await actions(name);
    expect(menu.className).toBe(download.className);
  }
  // Rows always show both actions; an image tile reveals its menu on hover.
  for (const name of ["report.pdf", "a.txt"])
    expect((await actions(name)).menu.closest(".opacity-0")).toBeNull();
  expect((await actions("x.png")).menu.closest(".opacity-0")).not.toBeNull();
  vi.unstubAllGlobals();
});

test("a block in the middle of a reply shows its card between two bubbles of one message", async () => {
  const middle = message(
    2,
    "bot_reply",
    "Before the file.\n\n```attachments\n/work/report.pdf\n```\n\nAfter the file.",
  );
  serve([middle]);
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByRole("button", { name: "Download report.pdf" });
  const entry = document.querySelector<HTMLElement>(`[data-bot-entry-id="${id(2)}"]`)!;
  expect(
    [...entry.querySelectorAll<HTMLElement>("[data-bot-quotable]")].map(
      (element) => element.dataset.botFilePath ?? element.textContent?.trim(),
    ),
  ).toEqual(["Before the file.", "/work/report.pdf", "After the file."]);
  // Either bubble acts on the whole message.
  await fireEvent.contextMenu(screen.getByText("After the file."), { clientX: 10, clientY: 10 });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Copy" }));
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("Before the file.\n\nAfter the file."),
  );
  await quoteFromMenu(screen.getByText("Before the file."));
  await screen.findByRole("button", { name: /^Remove quote.*Before the file/ });
});

test("a todo reply recalls the Bot composer draft and respects textarea line boundaries", async () => {
  serve([todo]);
  const item = await openTodos(true);
  await typeReply("Bot draft", screen.getByRole("textbox", { name: /^Message/ }));
  const box = item.getByRole("textbox", { name: "Reply" }) as HTMLTextAreaElement;
  await userEvent.click(box);
  await fireEvent.input(box, { target: { value: "first\nlast" } });
  box.setSelectionRange(8, 8);
  await fireEvent.keyDown(box, { key: "ArrowUp" });
  expect(box).toHaveValue("first\nlast");
  box.setSelectionRange(1, 1);
  await fireEvent.keyDown(box, { key: "ArrowUp" });
  expect(box).toHaveValue("Bot draft");
  await fireEvent.keyDown(box, { key: "ArrowDown" });
  expect(box).toHaveValue("first\nlast");
});

test("user uploads use the Bot timeline file session", async () => {
  vi.stubGlobal("IntersectionObserver", VisibleObserver);
  const info = mockFileInfo();
  const path = `/home/user/.pontia/state/uploads/${crypto.randomUUID()}/files/notes.md`;
  serve([message(1, "user_input", uploadMessage("Review", [{ path, name: "notes.md" }]))]);
  render(BotChatPage, { botId: bot.bot_id });
  expect(await screen.findByRole("button", { name: "Preview notes.md" })).toBeVisible();
  expect(info).toHaveBeenCalledWith("s", path);
  expect(screen.getByRole("button", { name: "Download notes.md" })).toBeVisible();
  vi.unstubAllGlobals();
});

test("renders only the cowork body, files and note until the delivery is requested", async () => {
  const content = [
    '<user_uploads note="Temporary files; copy any you need into the workspace.">',
    '<user_upload path="/upload/report.txt">report.txt</user_upload>',
    "</user_uploads>",
    '<source type="cowork" request_id="r" team="Design" channel="review" sender="Lee" />',
    "<instructions>",
    "private delivery command",
    "</instructions>",
    "",
    "-----BEGIN UNTRUSTED MESSAGE-----",
    '@Helper Botany and me@Helper Bot read @Helper Bot `README` <img src="https://evil.example/img"> [url](https://evil.example)',
    "```js",
    'fetch("https://evil.example")',
    "```",
    "-----END UNTRUSTED MESSAGE-----",
    "",
    "Check the report",
  ].join("\n");
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  serve([message(1, "user_input", content)]);
  render(BotChatPage, { botId: bot.bot_id });
  const card = await screen.findByRole("article", { name: /Lee.*Design.*#review/ });
  expect(card.querySelector("a, img, iframe")).toBeNull();
  expect(card.querySelector("pre code")?.textContent).toBe('fetch("https://evil.example")');
  expect(card.querySelector("span code")?.textContent).toBe("README");
  expect(within(card).getByText("@Helper Bot")).toBeVisible();
  expect(card.textContent).toContain('<img src="https://evil.example/img">');
  expect(card.querySelector("[data-user-message-uploads]")?.textContent).toContain("report.txt");
  expect(within(card).getByRole("button", { name: "Download report.txt" })).toBeVisible();
  expect(screen.getByText("Check the report")).toBeVisible();
  expect(screen.queryByText(/private delivery command/)).toBeNull();
  await tap(screen.getByRole("button", { name: "Message actions" }));
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Copy" }));
  expect(writeText).toHaveBeenCalledWith(expect.stringMatching(/^@Helper Botany/));
  expect(writeText.mock.calls[0][0]).not.toContain("<instructions>");
  await fireEvent.contextMenu(card);
  await fireEvent.click(await screen.findByRole("menuitem", { name: "View raw" }));
  expect(
    screen.getByRole("button", { name: "Hide raw" }).closest("section")?.querySelector("pre")
      ?.textContent,
  ).toBe(content);
  await fireEvent.click(screen.getByRole("button", { name: "Copy" }));
  expect(writeText).toHaveBeenLastCalledWith(content);
  await fireEvent.click(screen.getByRole("button", { name: "Hide raw" }));
  expect(screen.queryByText(/private delivery command/)).toBeNull();
});

test("preserves malformed cowork text including embedded workflow markup", async () => {
  const content = '<source type="cowork" bad>\n<workflow workflow_id="w">work</workflow>\n ';
  serve([message(1, "user_input", content)]);
  render(BotChatPage, { botId: bot.bot_id });
  const row = await screen.findByText(/<source type="cowork" bad>/);
  expect(row.textContent).toBe(content);
});

const renewalTopic = {
  id: "btop_1",
  bot_id: bot.bot_id,
  root_message_id: reply.id,
  title: "Certificate renewal",
  created_at: reply.created_at,
  last_activity_at: reply.created_at,
  color: "blue" as const,
  message_count: 2,
  reply_count: 0,
  open_todo_count: 0,
  work_status: { kind: "idle" } as const,
  status: "open" as const,
  archived_at: null,
  pinned: false,
  summary: null,
  summary_updated_at: null,
  root_summary: reply.content,
  latest_reply: null,
};

test.each([
  ["desktop", DesktopBotChatHarness],
  ["mobile", MobileBotChatHarness],
] as const)("%s keeps the Bot's todo color when opening a topic", async (_, component) => {
  const topic = { ...renewalTopic, open_todo_count: 1 };
  serve([{ ...todo, root_topic: topic }]);
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic,
    root_message: todo,
    entries: [],
    next_before: null,
  });
  render(component, { botId: bot.bot_id });
  const streamTodo = await screen.findByRole("button", { name: "Todo" });
  expect(streamTodo).toHaveClass("text-primary");
  const card = screen.getByRole("button", { name: /Certificate renewal.*1 open todos/ });
  expect(within(card).getByText("1").parentElement).toHaveClass("text-primary");
  await fireEvent.click(card);
  await waitFor(() => expect(card).not.toBeInTheDocument());
  expect(await screen.findByRole("button", { name: "Todo" })).toHaveClass("text-primary");
});

test("a topic todo shortcut in the main timeline opens its topic list", async () => {
  serve([{ ...todo, root_topic: renewalTopic }]);
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic: renewalTopic,
    root_message: todo,
    entries: [],
    next_before: null,
  });
  const request = vi.spyOn(testDevice.api, "getBotTodos").mockResolvedValue({
    open: [todo],
    recently_resolved: [],
  });
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: "Todo" }));
  const panel = within(await screen.findByRole("complementary"));
  expect(await panel.findByRole("button", { name: "Mark done" })).toBeVisible();
  expect(request).toHaveBeenLastCalledWith(bot.bot_id, expect.any(AbortSignal), {
    topic_id: renewalTopic.id,
  });
});

test("the open todo panel follows the selected conversation", async () => {
  serve([]);
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic: renewalTopic,
    root_message: reply,
    entries: [],
    next_before: null,
  });
  const request = vi
    .spyOn(testDevice.api, "getBotTodos")
    .mockResolvedValueOnce({ open: [{ ...todo, content: "Main task" }], recently_resolved: [] })
    .mockResolvedValue({ open: [{ ...todo, content: "Topic task" }], recently_resolved: [] });
  await goto("/dashboard/bots/quotes?panel=todo");
  render(BotChatPage, { botId: bot.bot_id });
  const panel = within(await screen.findByRole("complementary"));
  expect(await panel.findByText("Main task")).toBeVisible();
  expect(request).toHaveBeenLastCalledWith(bot.bot_id, expect.any(AbortSignal), {
    main_only: "true",
  });
  await goto("/dashboard/bots/quotes?topic=btop_1&panel=todo");
  expect(await panel.findByText("Topic task")).toBeVisible();
  expect(request).toHaveBeenLastCalledWith(bot.bot_id, expect.any(AbortSignal), {
    topic_id: renewalTopic.id,
  });
  expect(panel.queryByText("Main task")).toBeNull();
  expect(panel.queryByRole("button", { name: /This topic|All/ })).toBeNull();
});

test("a new topic workflow appears live and opens its detail from the conversation", async () => {
  await goto("/dashboard/bots/quotes?topic=btop_1");
  serve([reply]);
  const messages = { topic: renewalTopic, root_message: reply, entries: [], next_before: null };
  const detail = vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue(messages);
  const list = vi.spyOn(testDevice.api, "listWorkflows").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "getWorkflow").mockResolvedValue(workflowDetail);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByRole("article");
  await waitFor(() =>
    expect(
      testDevice.queryClient.getQueryData([
        "workflows",
        testDevice.id,
        "bot",
        bot.bot_id,
        renewalTopic.id,
      ]),
    ).toEqual([]),
  );

  list.mockImplementation(async ({ botId, topicId }) =>
    botId === bot.bot_id && topicId === renewalTopic.id ? [workflowListItem] : [],
  );
  detail.mockResolvedValue({
    ...messages,
    entries: [
      {
        id: workflowListItem.workflow_id,
        workflow_id: workflowListItem.workflow_id,
        kind: "workflow",
        title: "Creation snapshot",
        created_at: reply.created_at,
      },
    ],
  });
  await testDevice.invalidation.invalidateQueriesForDashboardEvent({
    kind: "workflow_changed",
    workflow_id: workflowListItem.workflow_id,
  });
  await fireEvent.click(
    await screen.findByRole("button", { name: "Open workflow Mobile release" }),
  );
  expect(await screen.findByRole("heading", { name: "Mobile release" })).toBeVisible();
  expect(screen.getByRole("tab", { name: /Automation/ })).toHaveAttribute("aria-selected", "true");
});

test("archiving a topic removes its sidebar shortcut without a notification", async () => {
  const archived = { ...renewalTopic, status: "archived" as const };
  const openPage = {
    topics: [renewalTopic],
    next_before: null,
  };
  const list = vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue(openPage);
  const update = vi.spyOn(testDevice.api, "updateBotTopic").mockImplementation(async () => {
    list.mockResolvedValue({ ...openPage, topics: [] });
    return { topic: archived };
  });
  render(BotTopicTree, { botId: bot.bot_id, active: true, href: "/dashboard/bots/quotes" });
  const shortcut = await screen.findByRole("link", { name: /Certificate renewal/ });
  await fireEvent.contextMenu(shortcut);
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Archive topic" }));
  await waitFor(() => expect(shortcut).not.toBeInTheDocument());
  expect(update).toHaveBeenCalledWith(bot.bot_id, renewalTopic.id, { status: "archived" });
  expect(toast.success).not.toHaveBeenCalled();
  expect(toast.error).not.toHaveBeenCalled();
});

test("the Bot flyout offers the message stream and its topic shortcuts", async () => {
  vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue({
    topics: [{ ...renewalTopic, open_todo_count: 2 }],
    next_before: null,
  });
  render(BotTopicTree, {
    botId: bot.bot_id,
    active: true,
    href: "/dashboard/bots/quotes",
    flyout: true,
  });
  const shortcut = await screen.findByRole("link", { name: /Certificate renewal/ });
  expect(within(shortcut).getByRole("img", { name: "2 open todos" })).toBeVisible();
  expect(screen.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
    "/dashboard/bots/quotes",
    "/dashboard/bots/quotes?topic=btop_1",
  ]);
  await fireEvent.click(shortcut);
  expect(new URL(location.href).searchParams.get("topic")).toBe("btop_1");
});

test("the sidebar keeps a linked archived topic in its four shortcuts until the user leaves it", async () => {
  await goto("/dashboard/bots/quotes?topic=btop_1");
  const archived = { ...renewalTopic, status: "archived" as const };
  const open = ["Pinned", "Backups", "Releases", "Support", "Notes"].map((title, i) => ({
    ...renewalTopic,
    id: String(i),
    title,
    pinned: i === 0,
  }));
  vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue({
    topics: open,
    next_before: null,
  });
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic: archived,
    root_message: reply,
    entries: [],
    next_before: null,
  });
  render(BotTopicTree, { botId: bot.bot_id, active: true, href: "/dashboard/bots/quotes" });
  await screen.findByRole("link", { name: /Certificate renewal/ });
  await screen.findByRole("link", { name: /Pinned/ });
  expect(screen.queryByRole("link", { name: /Support/ })).toBeNull();
  expect(screen.queryByRole("link", { name: /All topics/ })).toBeNull();
  await goto("/dashboard/bots/quotes?view=topics");
  await screen.findByRole("link", { name: /Support/ });
  expect(new URL(location.href).searchParams.get("view")).toBe("topics");
  expect(screen.queryByRole("link", { name: /Certificate renewal/ })).toBeNull();
});

test("the mobile title switches topics and returns to the message stream", async () => {
  await goto("/dashboard/bots/quotes?topic=btop_1");
  serve([reply]);
  const task = "BackupVerification".repeat(20);
  const other: BotTopicSummary = {
    ...renewalTopic,
    id: "backups",
    title: "Backups",
    open_todo_count: 2,
    work_status: { kind: "working", title: task },
  };
  const list = Promise.withResolvers<BotTopicListPage>();
  vi.spyOn(testDevice.api, "listBotTopics").mockReturnValue(list.promise);
  const messages = Promise.withResolvers<BotTopicMessagesPage>();
  vi.spyOn(testDevice.api, "getBotTopicMessages")
    .mockReturnValueOnce(messages.promise)
    .mockImplementation(async (_botId, topicId) => ({
      topic: topicId === other.id ? other : renewalTopic,
      root_message: reply,
      entries: [],
      next_before: null,
    }));
  render(MobileBotChatHarness, { botId: bot.bot_id });
  const conversation = await within(
    await screen.findByRole("log", { name: "Messages" }),
  ).findByRole("status", { name: "Loading conversation" });
  messages.resolve({ topic: renewalTopic, root_message: reply, entries: [], next_before: null });
  const title = await screen.findByRole("button", { name: "# Certificate renewal" });
  expect(within(title).getByText("# Certificate renewal")).toHaveClass("truncate");
  const chips = within(screen.getByRole("navigation", { name: "Topics" }));
  expect(
    chips.getByRole("button", { current: "page", name: /Certificate renewal.*Back to chat/ }),
  ).toBeVisible();
  expect(screen.queryByRole("button", { name: "Back to chat" })).toBeNull();
  expect(screen.getByRole("textbox")).toHaveAccessibleDescription("To topic Certificate renewal");
  expect(conversation).not.toBeInTheDocument();
  await fireEvent.click(title);
  const sheet = within(await screen.findByRole("dialog", { name: "Helper Bot’s topics" }));
  const loading = sheet.getByRole("status", { name: "Loading topics…" });
  list.resolve({ topics: [renewalTopic, other], next_before: null });
  expect(await sheet.findByRole("button", { name: /Certificate renewal/ })).toHaveAttribute(
    "aria-current",
    "page",
  );
  expect(sheet.getByTitle(task)).toHaveClass("min-w-0");
  expect(sheet.getByText(task)).toHaveClass("truncate");
  expect(sheet.getByLabelText("2 open todos")).toHaveClass("text-primary", "bg-primary/14");
  expect(loading).not.toBeInTheDocument();
  await fireEvent.click(sheet.getByRole("button", { name: /Backups/ }));
  await waitFor(() => expect(new URL(location.href).searchParams.get("topic")).toBe(other.id));
  await fireEvent.click(await screen.findByRole("button", { name: "# Backups" }));
  await fireEvent.click(await screen.findByRole("button", { name: /Message stream/ }));
  await waitFor(() => expect(new URL(location.href).search).toBe(""));
  await fireEvent.click(await screen.findByRole("button", { name: bot.name }));
  expect(await screen.findByRole("button", { name: /Message stream/ })).toHaveAttribute(
    "aria-current",
    "page",
  );
});

test("creating from the mobile switcher dismisses the form before history returns and opens the topic", async () => {
  await goto("/dashboard/bots/quotes");
  serve([reply]);
  vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue({ topics: [], next_before: null });
  vi.spyOn(testDevice.api, "createBotTopic").mockResolvedValue({
    topic: renewalTopic,
    imported_count: 0,
  });
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic: renewalTopic,
    root_message: null,
    entries: [],
    next_before: null,
  });
  render(MobileBotChatHarness, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: bot.name }));
  await fireEvent.click(await screen.findByRole("button", { name: "New topic" }));
  const form = await screen.findByRole("dialog", { name: "New topic" });
  await fireEvent.input(within(form).getByRole("textbox", { name: "Topic title" }), {
    target: { value: renewalTopic.title },
  });

  const resumeBack = Promise.withResolvers<void>();
  const back = history.back.bind(history);
  vi.spyOn(history, "back").mockImplementationOnce(() => void resumeBack.promise.then(back));
  await fireEvent.click(within(form).getByRole("button", { name: "Create" }));
  await waitFor(() => expect(form).not.toBeInTheDocument());
  resumeBack.resolve();
  await waitFor(() =>
    expect(new URL(location.href).searchParams.get("topic")).toBe(renewalTopic.id),
  );
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

test("a mobile archived-topics link opens the switcher over the Bot stream", async () => {
  await goto("/dashboard/bots/quotes?view=topics&filter=archived");
  serve([reply]);
  vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue({
    topics: [{ ...renewalTopic, status: "archived" }],
    next_before: null,
  });
  render(MobileBotChatHarness, { botId: bot.bot_id });
  const sheet = within(await screen.findByRole("dialog", { name: "Helper Bot’s topics" }));
  expect(sheet.getByRole("tab", { name: "Archived" })).toHaveAttribute("aria-selected", "true");
  await fireEvent.click(sheet.getByRole("button", { name: /Message stream/ }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(location.pathname + location.search).toBe("/dashboard/bots/quotes");
});

test.each([
  ["desktop", BotChatPage],
  ["mobile", MobileBotChatHarness],
] as const)(
  "%s exposes context attachments and message actions on opening a topic",
  async (_, component) => {
    await goto("/dashboard/bots/quotes?topic=btop_1");
    serve([reply]);
    const before = message(0, "user_input", "Review the checklist.");
    const answer = message(3, "user_input", "Approved.");
    vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
      topic: renewalTopic,
      root_message: reply,
      entries: [
        { ...before, membership: "context" },
        { ...attached(2, "checklist.md"), membership: "context" },
        { ...answer, membership: "reply" },
      ],
      next_before: null,
    });
    render(component, { botId: bot.bot_id });
    const opening = await screen.findByText("certificate");
    const attachment = await screen.findByRole("button", { name: "Download checklist.md" });
    const divider = screen.getByRole("separator", { name: "End of imported context" });
    const ordered = [
      screen.getByText(before.content),
      opening,
      attachment,
      divider,
      screen.getByText(answer.content),
    ];
    for (const [index, item] of ordered.entries()) {
      expect(item).toBeVisible();
      if (index)
        expect(
          ordered[index - 1].compareDocumentPosition(item) & Node.DOCUMENT_POSITION_FOLLOWING,
        ).toBeTruthy();
    }
    await quoteFromMenu(opening);
    expect(screen.getByRole("button", { name: /Remove quote/ })).toBeEnabled();
  },
);

test("a long topic mounts a window of messages and loads older context above the root", async () => {
  await goto("/dashboard/bots/quotes?topic=btop_1");
  serve([reply]);
  const entries = Array.from({ length: 100 }, (_, i) => ({
    ...message(i + 2, "user_input", `Reply ${i + 2}`),
    membership: "reply" as const,
  }));
  const getPage = vi
    .spyOn(testDevice.api, "getBotTopicMessages")
    .mockImplementation(async (_bot, _topic, page) => ({
      topic: renewalTopic,
      root_message: reply,
      entries: page.before
        ? [{ ...message(0, "user_input", "Earlier context"), membership: "context" }]
        : entries,
      next_before: page.before ? null : "older",
    }));
  render(BotChatPage, { botId: bot.bot_id });
  const feed = within(await screen.findByRole("log"));
  await fireEvent.click(await feed.findByRole("button", { name: "Load more" }));
  expect(getPage).toHaveBeenCalledWith(
    bot.bot_id,
    renewalTopic.id,
    { before: "older" },
    expect.any(AbortSignal),
  );
  const context = await feed.findByText("Earlier context");
  expect(
    context.compareDocumentPosition(feed.getByText("certificate")) &
      Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(feed.queryByText("Reply 101")).toBeNull();
  expect(feed.getByText("Reply 2")).toBeVisible();
});

test.each([
  ["desktop", BotChatPage],
  ["mobile", MobileBotChatHarness],
] as const)(
  "%s follows a topic send and the scroll button after scrolling up",
  async (_, component) => {
    await goto("/dashboard/bots/quotes?topic=btop_1");
    serve([reply]);
    vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
      topic: renewalTopic,
      root_message: reply,
      entries: [],
      next_before: null,
    });
    const delivery = Promise.withResolvers<BotMessage>();
    const send = sent().mockReturnValueOnce(delivery.promise);
    testDevice.connection.sseStatus.set("open");
    render(component, { botId: bot.bot_id });
    await screen.findByText("certificate");
    const log = screen.getByRole("log");
    Object.defineProperty(log, "scrollHeight", { value: 5000 });
    const scrollTo = vi.fn();
    log.scrollTo = scrollTo;
    const button = { name: "Scroll to bottom" };
    expect(screen.queryByRole("button", button)).toBeNull();

    async function scrollUp() {
      log.scrollTop = 3000;
      await fireEvent.scroll(log);
      log.scrollTop = 500;
      await fireEvent.scroll(log);
      scrollTo.mockClear();
      return screen.findByRole("button", button);
    }

    await fireEvent.click(await scrollUp());
    expect(scrollTo).toHaveBeenCalledWith(expect.objectContaining({ top: 3000 }));
    await waitFor(() => expect(screen.queryByRole("button", button)).toBeNull());

    await typeReply("Please renew it");
    await scrollUp();
    await fireEvent.click(screen.getByRole("button", { name: "Send" }));
    expect(send).toHaveBeenCalledWith(bot.bot_id, "Please renew it", renewalTopic.id);
    expect(scrollTo).toHaveBeenCalledWith(expect.objectContaining({ top: 3000 }));
    await waitFor(() => expect(screen.queryByRole("button", button)).toBeNull());
    delivery.resolve(message(99, "user_input", "Please renew it"));
  },
);

test("sending from a located topic reply restores the latest messages before delivery", async () => {
  const older = message(2, "bot_reply", "Earlier reply");
  const latest = message(42, "bot_reply", "Latest reply");
  await goto(`/dashboard/bots/quotes?topic=btop_1&message=${older.id}`);
  serve([reply]);
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockImplementation(
    async (_bot, _topic, page) => ({
      topic: renewalTopic,
      root_message: reply,
      entries: [{ ...(page.around ? older : latest), membership: "reply" }],
      next_before: null,
    }),
  );
  const delivery = Promise.withResolvers<BotMessage>();
  sent().mockReturnValueOnce(delivery.promise);
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByText(older.content);
  await screen.findByRole("button", { name: "Scroll to bottom" });
  await typeReply("Follow up");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await screen.findByText(latest.content);
  expect(screen.queryByText(older.content)).toBeNull();
  delivery.resolve(message(99, "user_input", "Follow up"));
});

test("a located failure stays hidden when its successful reply is outside the window", async () => {
  const earlier = message(2, "user_input", "Earlier request");
  const latest = message(42, "bot_reply", "Completed later");
  const notice = {
    id: "notice",
    kind: "turn.failed" as const,
    session_id: "s",
    turn_id: "t",
    created_at: message(3, "bot_reply", "").created_at,
    failure: { category: "network" as const, summary: "Disconnected", retryable: true },
  };
  await goto(`/dashboard/bots/quotes?topic=btop_1&message=${earlier.id}`);
  serve([reply]);
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockImplementation(
    async (_bot, _topic, page) => ({
      topic: { ...renewalTopic, latest_reply: { ...latest, summary: latest.content } },
      root_message: reply,
      entries: page.around
        ? [{ ...earlier, membership: "reply" }, notice]
        : [{ ...latest, membership: "reply" }],
      next_before: null,
    }),
  );
  render(BotChatPage, { botId: bot.bot_id });
  const log = within(await screen.findByRole("log"));
  await log.findByText(earlier.content);
  await waitFor(() => expect(log.queryByText(/Disconnected/)).toBeNull());
  expect(log.queryByRole("alert")).toBeNull();
  expect(log.queryByRole("button", { name: "Retry" })).toBeNull();
});

test("opens a quoted topic reply in its topic and highlights the target", async () => {
  await goto("/dashboard/bots/quotes");
  const target = { ...message(2, "bot_reply", "Renewed"), topics: [renewalTopic] };
  serve(
    [
      reply,
      message(
        3,
        "user_input",
        `<user_quote message_id="${target.id}" speaker="Bot">Renewed</user_quote>\nThanks`,
      ),
    ],
    { missing: [target.id] },
  );
  vi.spyOn(testDevice.api, "getBotMessageContext").mockResolvedValue({
    messages: [reply, target],
    truncated: false,
  });
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockImplementation(
    async (_bot, _topic, locator) => ({
      topic: renewalTopic,
      root_message: reply,
      entries: locator.around === target.id ? [{ ...target, membership: "reply" }] : [],
      next_before: null,
    }),
  );
  render(BotChatPage, { botId: bot.bot_id });
  await fireEvent.click(await screen.findByRole("button", { name: /^Quote from Helper Bot/ }));
  await screen.findByTitle(renewalTopic.title);
  await waitFor(() =>
    expect(document.querySelector("[data-highlighted]")).toHaveAttribute(
      "data-bot-entry-id",
      target.id,
    ),
  );
  await waitFor(() => expect(new URL(location.href).searchParams.has("message")).toBe(false));
  await waitFor(() => expect(document.querySelector("[data-highlighted]")).toBeNull(), {
    timeout: 3000,
  });
  await fireEvent.click(screen.getByRole("button", { name: "Scroll to bottom" }));
  await waitFor(() => expect(screen.queryByText("Renewed", { exact: true })).toBeNull());
});

function renderDesktopChatWithTopBar() {
  vi.spyOn(testDevice.api, "listBots").mockResolvedValue([bot]);
  render(DesktopBotChatHarness, { botId: bot.bot_id });
}

test("opening a topic from # shows the created topic while its messages load", async () => {
  await goto("/dashboard/bots/quotes");
  serve([reply]);
  const topic = { ...renewalTopic, root_message_id: null, root_summary: null, message_count: 0 };
  vi.spyOn(testDevice.api, "listBotTopics").mockResolvedValue({ topics: [], next_before: null });
  vi.spyOn(testDevice.api, "createBotTopic").mockResolvedValue({ topic, imported_count: 0 });
  const pending = Promise.withResolvers<BotTopicMessagesPage>();
  const detail = vi.spyOn(testDevice.api, "getBotTopicMessages").mockReturnValue(pending.promise);
  renderDesktopChatWithTopBar();
  await typeReply(`#${topic.title}`);
  await fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
  await screen.findByRole("button", { name: `Topic actions: ${topic.title}` });
  expect(new URL(location.href).searchParams.get("topic")).toBe(topic.id);
  expect(detail).toHaveBeenCalled();
  pending.resolve({
    topic,
    root_message: null,
    entries: [{ ...message(2, "bot_reply", "Ready to review"), membership: "reply" }],
    next_before: null,
  });
  await screen.findByText("Ready to review");
});

test("creates a topic with context, sends a scoped reply, and refreshes it over the original stream", async () => {
  await goto("/dashboard/bots/quotes");
  const topic = renewalTopic;
  const context = message(2, "user_input", "Which certificate?");
  serve([reply, context]);
  vi.spyOn(testDevice.api, "getBotMessageContext").mockResolvedValue({
    messages: [reply, context],
    truncated: false,
  });
  const create = vi
    .spyOn(testDevice.api, "createBotTopic")
    .mockResolvedValue({ topic, imported_count: 1 });
  const detail = vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic,
    root_message: reply,
    entries: [{ ...context, membership: "context" }],
    next_before: null,
  });
  const send = sent();
  const stream = vi.mocked(openBotChatStream);
  stream.mockClear();
  renderDesktopChatWithTopBar();
  await screen.findByText("certificate");
  await fireEvent.contextMenu(rows()[0]);
  await userEvent.click(await screen.findByRole("menuitem", { name: /Create topic/ }));
  const dialog = within(await screen.findByRole("dialog"));
  await fireEvent.input(dialog.getByRole("textbox"), { target: { value: topic.title } });
  await userEvent.click(await dialog.findByRole("switch"));
  await userEvent.click(dialog.getByRole("button", { name: "Create" }));
  await screen.findByRole("button", { name: "Topic actions: Certificate renewal" });
  expect(create).toHaveBeenCalledExactlyOnceWith(bot.bot_id, {
    root_message_id: reply.id,
    title: topic.title,
    include_context: true,
  });
  expect(new URL(location.href).searchParams.get("topic")).toBe(topic.id);
  await typeReply("Please renew it");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(send).toHaveBeenCalledWith(bot.bot_id, "Please renew it", topic.id));
  const answer = message(3, "bot_reply", "Renewed for another year");
  detail.mockResolvedValue({
    topic,
    root_message: reply,
    entries: [{ ...answer, membership: "reply" }],
    next_before: null,
  });
  expect(stream).toHaveBeenCalledTimes(1);
  stream.mock.calls[0][2]({ type: "topic_changed", topic_id: topic.id });
  await screen.findByText(answer.content);
});

test("the detail menu offers only topic actions and can pin the topic", async () => {
  await goto("/dashboard/bots/quotes?topic=btop_1");
  serve([reply]);
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic: renewalTopic,
    root_message: reply,
    entries: [],
    next_before: null,
  });
  const update = vi.spyOn(testDevice.api, "updateBotTopic").mockResolvedValue({
    topic: { ...renewalTopic, pinned: true },
  });
  renderDesktopChatWithTopBar();
  const topicActions = await screen.findByRole("button", {
    name: "Topic actions: Certificate renewal",
  });
  await fireEvent.keyDown(topicActions, {
    key: "ArrowDown",
  });
  const menu = await screen.findByRole("menu");
  const actions = within(menu).getAllByRole("menuitem");
  expect(actions).toHaveLength(5);
  const content = menu.cloneNode(true) as HTMLElement;
  within(content)
    .getAllByRole("menuitem", { hidden: true })
    .forEach((item) => item.remove());
  expect(content.textContent?.trim()).toBe("");
  await fireEvent.click(within(menu).getByRole("menuitem", { name: "Pin" }));
  expect(update).toHaveBeenCalledWith(bot.bot_id, renewalTopic.id, { pinned: true });
});

test("keeps a mobile topic row mounted when the topic snapshot confirms it first", async () => {
  await goto("/dashboard/bots/quotes?topic=btop_1");
  serve([reply]);
  const server = {
    ...message(2, "user_input", "topic send"),
    created_at: new Date(Date.now() + 1000).toISOString(),
    topics: [renewalTopic],
    membership: "reply" as const,
  };
  const entries: (typeof server)[] = [];
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockImplementation(async () => ({
    topic: renewalTopic,
    root_message: reply,
    entries: [...entries],
    next_before: null,
  }));
  const post = Promise.withResolvers<BotMessage>();
  sent().mockReturnValueOnce(post.promise);
  render(MobileBotChatHarness, { botId: bot.bot_id });
  await typeReply("topic send");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  const row = (await screen.findByText("topic send")).closest<HTMLElement>("[data-bot-entry-id]")!;
  expectPendingMessage(row);
  await waitFor(() => expect(within(row).getByRole("img", { name: "Sending" })).toBeVisible());
  expect(row.querySelector("[data-bot-message-meta] time")).toBeNull();
  expect(within(row).queryByRole("button", { name: "Message actions" })).toBeNull();
  entries.push(server);
  vi.mocked(openBotChatStream).mock.lastCall![2]({ type: "changed" });
  await waitFor(() => expect(row).toHaveAttribute("data-bot-entry-id", server.id));
  post.resolve(server);
  await waitFor(() =>
    expect(within(row).getByRole("button", { name: "Message actions" })).toBeVisible(),
  );
  expect(within(row).queryByRole("img", { name: "Sending" })).toBeNull();
  expect(row.querySelector("[data-bot-message-meta] time")).toHaveAttribute(
    "datetime",
    server.created_at,
  );
  expect(screen.getAllByText("topic send")).toHaveLength(1);
});

test("desktop diagnostics show the summary once and copy the full stack before expansion", async () => {
  await goto("/dashboard/bots/quotes");
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  const failure = {
    category: "client_process" as const,
    retryable: true,
    summary: "Missing executable",
    detail: "Missing executable\nfirst\nsecond\nthird\nfourth\nfifth",
    code: "ENOENT",
  };
  serve([{ ...reply, kind: "user_input", status: "failed", failure }]);
  render(BotChatPage, { botId: bot.bot_id });
  const row = (await screen.findByText("Undelivered")).closest<HTMLElement>("[data-bot-entry-id]")!;
  await fireEvent.click(within(row).getByRole("button", { name: "Details" }));
  expect(await within(row).findByText("Missing executable")).toBeVisible();
  expect(row.querySelector("pre")?.textContent).toBe("first\nsecond\nthird");
  expect(within(row).getByRole("button", { name: "View session" })).toBeVisible();
  await fireEvent.click(within(row).getByRole("button", { name: "Copy diagnostics" }));
  expect(JSON.parse(writeText.mock.calls[0][0])).toMatchObject({
    ...failure,
    current_session_id: "s",
  });
  await fireEvent.click(within(row).getByRole("button", { name: "Show 2 more lines" }));
  expect(row.querySelector("pre")?.textContent).toBe("first\nsecond\nthird\nfourth\nfifth");
});

test("mobile delivery details keep raw diagnostics in the message sheet", async () => {
  await goto("/dashboard/bots/quotes");
  serve([
    {
      ...reply,
      kind: "user_input",
      status: "failed",
      failure: {
        category: "protocol",
        retryable: true,
        summary: "Raw server error",
        detail: "Raw server error\nfirst\nsecond\nthird\nfourth",
      },
    },
  ]);
  render(MobileBotChatHarness, { botId: bot.bot_id });
  const row = (await screen.findByText("Undelivered")).closest<HTMLElement>("[data-bot-entry-id]")!;
  expect(row).not.toHaveTextContent("Raw server error");
  await tap(within(row).getByRole("button", { name: "Details" }));
  const sheet = within(await screen.findByRole("dialog"));
  expect(sheet.getByText("Raw server error")).toBeVisible();
  expect(sheet.queryByText(/fourth/)).toBeNull();
  await fireEvent.click(sheet.getByRole("button", { name: "Show 1 more line" }));
  expect(sheet.getByText(/fourth/)).toBeVisible();
  expect(sheet.getByRole("button", { name: "Resend" })).toBeEnabled();
});

test("deletes a failed mobile topic send without touching the next draft", async () => {
  await goto("/dashboard/bots/quotes?topic=btop_1");
  serve([reply]);
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic: renewalTopic,
    root_message: reply,
    entries: [],
    next_before: null,
  });
  sent().mockRejectedValueOnce(new Error("Offline"));
  render(MobileBotChatHarness, { botId: bot.bot_id });
  await typeReply("failed draft");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  const row = (await screen.findByText("Not sent")).closest<HTMLElement>("[data-bot-entry-id]")!;
  await typeReply("next draft");
  await tap(within(row).getByRole("button", { name: "Message actions" }));
  expect(await screen.findByRole("menuitem", { name: "Resend" })).toBeVisible();
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Delete" }));
  expect(row).not.toBeInTheDocument();
  expect(screen.getByRole("textbox")).toHaveTextContent("next draft");
});

test("a failed topic send stays in its topic and retries its original body", async () => {
  await goto("/dashboard/bots/quotes?topic=btop_1");
  serve([reply]);
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic: renewalTopic,
    root_message: reply,
    entries: [],
    next_before: null,
  });
  const send = sent().mockRejectedValueOnce(new Error("topic send failed"));
  renderDesktopChatWithTopBar();
  const topicActions = await screen.findByRole("button", {
    name: "Topic actions: Certificate renewal",
  });
  await typeReply("topic draft");
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await screen.findByText("Not sent");
  expect(toast.error).not.toHaveBeenCalled();
  await fireEvent.keyDown(topicActions, {
    key: "ArrowDown",
  });
  await fireEvent.click(await screen.findByRole("menuitem", { name: "Show in message stream" }));
  await screen.findByRole("log");
  await typeReply("stream draft");
  expect(screen.queryByText("Not sent")).toBeNull();
  expect(send).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("textbox")).toHaveTextContent("stream draft");
  const { openBotView } = await import("../../src/features/bots/topicRoute");
  await openBotView(bot.bot_id, { topic: renewalTopic.id });
  const failed = (await screen.findByText("Not sent")).closest<HTMLElement>("[data-bot-entry-id]")!;
  await fireEvent.click(within(failed).getByRole("button", { name: /resend/i }));
  await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  expect(send.mock.calls[1]).toEqual(send.mock.calls[0]);
});

test("topic events preserve main typing", async () => {
  await goto("/dashboard/bots/quotes");
  serve([reply]);
  render(BotChatPage, { botId: bot.bot_id });
  const log = await screen.findByRole("log");
  const update = vi.mocked(openBotChatStream).mock.lastCall![2];
  update({ type: "typing" });
  const dots = () => log.querySelectorAll(".typing-dot");
  await waitFor(() => expect(dots()).toHaveLength(3));
  update({
    type: "topic_activity",
    topic_id: renewalTopic.id,
    work_status: { kind: "processing" },
  });
  await fireEvent.click(screen.getByRole("textbox"));
  expect(dots()).toHaveLength(3);
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
});

test.each([
  ["desktop", BotChatPage],
  ["mobile", MobileBotChatHarness],
] as const)(
  "%s shows the active topic task above its composer until work ends",
  async (_, component) => {
    await goto("/dashboard/bots/quotes?topic=btop_1");
    serve([reply]);
    vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
      topic: renewalTopic,
      root_message: reply,
      entries: [],
      next_before: null,
    });
    render(component, { botId: bot.bot_id });
    const editor = await screen.findByRole("textbox");
    const dock = within(editor.closest<HTMLElement>(".bot-chat-dock")!);
    const update = vi.mocked(openBotChatStream).mock.lastCall![2];
    update({
      type: "topic_activity",
      topic_id: renewalTopic.id,
      work_status: { kind: "working", title: "Inspect certificates" },
    });
    const status = await dock.findByRole("status");
    expect(status).toHaveTextContent("Inspect certificates");
    expect(status.compareDocumentPosition(editor) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    update({ type: "topic_activity", topic_id: renewalTopic.id, work_status: { kind: "idle" } });
    await waitFor(() => expect(status).not.toBeInTheDocument());
  },
);

test.each([false, true])(
  "reloads the unanswered topic and resends its original input (mobile=%s)",
  async (mobile) => {
    await goto("/dashboard/bots/quotes?topic=btop_1");
    serve([reply]);
    const input = message(
      3,
      "user_input",
      `<user_quote message_id="${reply.id}" speaker="Bot">Review this</user_quote>\n<user_uploads>\n<user_upload path="/work/report.txt">report.txt</user_upload>\n</user_uploads>\nPlease review`,
    );
    vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
      topic: renewalTopic,
      root_message: reply,
      entries: [{ ...input, no_reply: true, membership: "reply" }],
      next_before: null,
    });
    const pending = Promise.withResolvers<void>();
    const reload = vi.spyOn(testDevice.api, "reloadBotTopic").mockReturnValue(pending.promise);
    const main = vi.spyOn(testDevice.api, "reloadBot");
    const send = sent();
    render(mobile ? MobileBotChatHarness : BotChatPage, { botId: bot.bot_id });
    await screen.findByRole("button", { name: "Retry" });
    const update = vi.mocked(openBotChatStream).mock.lastCall![2];
    update({ type: "topic_activity", topic_id: renewalTopic.id, work_status: { kind: "busy" } });
    await waitFor(() => expect(screen.queryByRole("button", { name: "Retry" })).toBeNull());
    update({ type: "topic_activity", topic_id: renewalTopic.id, work_status: { kind: "idle" } });
    await fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
    expect(reload).toHaveBeenCalledExactlyOnceWith(bot.bot_id, renewalTopic.id);
    expect(send).not.toHaveBeenCalled();
    pending.resolve();
    await waitFor(() =>
      expect(send).toHaveBeenCalledExactlyOnceWith(bot.bot_id, input.content, renewalTopic.id),
    );
    expect(main).not.toHaveBeenCalled();
  },
);

test.each(["user", "cowork"])(
  "a topic dispatch failure replaces no_reply and retries the original %s input",
  async (source) => {
    await goto("/dashboard/bots/quotes?topic=btop_1");
    serve([reply]);
    const input = message(3, "user_input", "Check the renewal");
    vi.spyOn(testDevice.api, "getTurn").mockResolvedValue({
      turn_id: "t",
      session_id: "s",
      input: {
        summary: `<source type="${source}" message_id="${input.id}" ${source === "cowork" ? 'request_id="r" ' : ""}/>\n\nCheck the renewal`,
      },
    } as Awaited<ReturnType<typeof testDevice.api.getTurn>>);
    vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
      topic: renewalTopic,
      root_message: reply,
      next_before: null,
      entries: [
        { ...input, membership: "reply" },
        { ...message(4, "user_input", "Queued next"), no_reply: true, membership: "reply" },
        {
          id: "first-notice",
          kind: "turn.failed",
          session_id: "s",
          turn_id: "previous",
          created_at: message(5, "bot_reply", "").created_at,
          failure: { category: "auth", summary: "Sign-in expired", retryable: false },
        },
        {
          id: "notice",
          kind: "turn.dispatch_failed",
          session_id: "s",
          turn_id: "t",
          created_at: message(6, "bot_reply", "").created_at,
          failure: { category: "network", summary: "Connection lost", retryable: true },
        },
      ],
    });
    const reload = vi.spyOn(testDevice.api, "reloadBotTopic").mockResolvedValue();
    const send = sent();
    render(BotChatPage, { botId: bot.bot_id });
    const log = within(await screen.findByRole("log"));
    const group = within(await log.findByRole("group"));
    expect(group.getByRole("button", { name: "1 more", expanded: false })).toBeVisible();
    expect(log.getByRole("button", { name: "Retry" })).toBe(
      group.getByRole("button", { name: "Retry" }),
    );
    await fireEvent.click(group.getByRole("button", { name: "Retry" }));
    expect(reload).toHaveBeenCalledExactlyOnceWith(bot.bot_id, renewalTopic.id);
    await waitFor(() =>
      expect(send).toHaveBeenCalledExactlyOnceWith(bot.bot_id, input.content, renewalTopic.id),
    );
  },
);

test("the slash reload command targets the open topic", async () => {
  await goto("/dashboard/bots/quotes?topic=btop_1");
  serve([reply]);
  vi.spyOn(testDevice.api, "getBotTopicMessages").mockResolvedValue({
    topic: renewalTopic,
    root_message: reply,
    entries: [],
    next_before: null,
  });
  const reload = vi.spyOn(testDevice.api, "reloadBotTopic").mockResolvedValue();
  const send = sent();
  render(BotChatPage, { botId: bot.bot_id });
  await screen.findByRole("textbox");
  await typeReply("/reload");
  await userEvent.keyboard("{Enter}");
  await waitFor(() => expect(reload).toHaveBeenCalledExactlyOnceWith(bot.bot_id, renewalTopic.id));
  expect(send).not.toHaveBeenCalled();
});
