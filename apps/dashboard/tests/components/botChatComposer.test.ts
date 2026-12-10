import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import type { BotEntry, BotWorkStatus } from "../../src/api/types";
import BotChatPage from "../../src/pages/BotChatPage.svelte";
import { loadUploadRecords, saveUploadRecord } from "../../src/lib/uploads/records";

const toast = vi.hoisted(() => ({
  error: vi.fn(),
  info: vi.fn(),
  success: vi.fn(),
  warning: vi.fn(),
  dismiss: vi.fn(),
}));
vi.mock("svelte-sonner", () => ({ toast }));

afterEach(() => {
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

type ToastAction = { label: string; onClick: (event: MouseEvent) => void };
function lastToastAction(): ToastAction {
  return (toast.error.mock.lastCall![1] as { action: ToastAction }).action;
}

async function openChat(entries: BotEntry[] = [], status: BotWorkStatus = { kind: "idle" }) {
  testDevice.connection.sseStatus.set("open");
  const botId = crypto.randomUUID();
  const scope = `bot-test:${botId}`;
  const draft = `bot:${botId}`;
  vi.spyOn(testDevice.access, "uploadStorageScope").mockResolvedValue(scope);
  vi.spyOn(testDevice.api, "getBotMessages").mockResolvedValue({
    bot: {
      bot_id: botId,
      name: "Bot",
      description: null,
      avatar_shape: "classic",
      avatar_color: "blue",
      client_type: "pi",
      client_key: "default",
      model: "test",
      reasoning_effort: null,
    },
    entries,
    next_before: null,
    file_link_session: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    notice_session_id: null,
    generation_notice: null,
    status,
  });
  await saveUploadRecord({
    scope,
    draft,
    key: crypto.randomUUID(),
    uploadId: "upload-1",
    name: "report.txt",
    size: 3,
    sha256: "a".repeat(64),
  });
  vi.spyOn(testDevice.uploads, "uploadRequest").mockResolvedValue({
    upload_id: "upload-1",
    name: "report.txt",
    size: 3,
    sha256: "a".repeat(64),
    offset: 3,
    completed: true,
    path: "/device/report.txt",
    created_at: "2026-11-18T00:00:00Z",
  });
  const send = vi.spyOn(testDevice.api, "sendBotMessage");
  render(BotChatPage, { botId });
  const submit = await screen.findByRole("button", { name: "Send" });
  await waitFor(() => expect(submit).toBeEnabled());
  return { botId, scope, draft, send, submit };
}

const attachment =
  '<user_uploads note="Temporary files; copy any you need into the workspace.">\n<user_upload path="/device/report.txt">report.txt</user_upload>\n</user_uploads>';

test("sends a file without text to the Bot and clears the attachment draft", async () => {
  const { botId, scope, draft, send, submit } = await openChat();
  send.mockResolvedValue({
    id: "m1",
    status: "normal",
    kind: "user_input",
    content: attachment,
    created_at: "2026-11-18T00:00:01Z",
  });
  await fireEvent.click(submit);
  await waitFor(() => expect(send).toHaveBeenCalledExactlyOnceWith(botId, attachment));
  await waitFor(async () => expect(await loadUploadRecords(scope, draft)).toEqual([]));
  expect(submit).toBeDisabled();
});

test("acknowledges queued Bot input without offering a failed-send retry", async () => {
  const { send, submit } = await openChat();
  send.mockResolvedValue({
    id: "queued",
    status: "normal",
    delivery: "queued",
    kind: "user_input",
    content: attachment,
    created_at: "2026-11-18T00:00:01Z",
  });
  await fireEvent.click(submit);
  await waitFor(() => expect(toast.info).toHaveBeenCalledOnce());
  expect(toast.error).not.toHaveBeenCalled();
  expect(screen.queryByRole("button", { name: "Click to resend" })).not.toBeInTheDocument();
});

test("waits for accepted delivery before showing a pending user message", async () => {
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(56);
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return this.getAttribute("role") === "log" ? 640 : 56;
  });
  const { send, submit } = await openChat();
  const delivery =
    Promise.withResolvers<Awaited<ReturnType<typeof testDevice.api.sendBotMessage>>>();
  send.mockReturnValue(delivery.promise);

  await fireEvent.click(submit);

  await waitFor(() => expect(send).toHaveBeenCalledOnce());
  const log = screen.getByRole("log");
  expect(log.querySelector('[aria-busy="true"]')).not.toBeInTheDocument();
  expect(submit).toBeDisabled();
  delivery.resolve({
    id: "accepted",
    status: "normal",
    delivery: "accepted",
    kind: "user_input",
    content: attachment,
    created_at: "2026-11-18T00:00:01Z",
  });
  await waitFor(() => expect(log.querySelector('[aria-busy="true"]')).toBeInTheDocument());
  expect(within(log).getAllByTitle("/device/report.txt")).toHaveLength(1);
});

test("keeps text and attachments after a rejected send so the user can retry", async () => {
  const { botId, scope, draft, send, submit } = await openChat();
  send.mockRejectedValueOnce(new Error("Offline")).mockResolvedValueOnce({
    id: "m2",
    status: "normal",
    kind: "user_input",
    content: attachment,
    created_at: "2026-11-18T00:00:02Z",
  });
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, "Read this report");
  await fireEvent.click(submit);
  await waitFor(() => expect(submit).toBeEnabled());
  expect(editor).toHaveTextContent("Read this report");
  expect(editor).not.toHaveTextContent("user_upload");
  expect(await loadUploadRecords(scope, draft)).toHaveLength(1);
  await fireEvent.click(submit);
  await waitFor(async () => expect(await loadUploadRecords(scope, draft)).toEqual([]));
  expect(send).toHaveBeenNthCalledWith(2, botId, `${attachment}\nRead this report`);
  expect(editor.textContent).toBe("");
});

test("reports a rejected send in a toast whose Retry action sends the kept draft again", async () => {
  const { botId, send, submit } = await openChat();
  send.mockRejectedValueOnce(new Error("Offline")).mockResolvedValueOnce({
    id: "m3",
    status: "normal",
    kind: "user_input",
    content: attachment,
    created_at: "2026-11-18T00:00:03Z",
  });
  await fireEvent.click(submit);
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledExactlyOnceWith(
      "Offline",
      expect.objectContaining({ id: "bot-action-error" }),
    ),
  );
  expect(screen.queryByText("Offline")).not.toBeInTheDocument();
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  await waitFor(() => expect(submit).toBeEnabled());
  const action = lastToastAction();
  expect(action.label).toBe("Retry");
  action.onClick(new MouseEvent("click"));
  await waitFor(() => expect(send).toHaveBeenNthCalledWith(2, botId, attachment));
});

test("reports a failed message retry in a toast with a Retry action", async () => {
  const failed: BotEntry = {
    id: "m4",
    status: "failed",
    kind: "user_input",
    content: "Hello",
    created_at: "2026-11-18T00:00:04Z",
  };
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(56);
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return this.getAttribute("role") === "log" ? 640 : 56;
  });
  const { botId } = await openChat([failed]);
  const retry = vi
    .spyOn(testDevice.api, "retryBotMessage")
    .mockRejectedValueOnce(new Error("Still offline"))
    .mockResolvedValueOnce({ ...failed, status: "normal" });
  await fireEvent.click(await screen.findByRole("button", { name: "Click to resend" }));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledExactlyOnceWith(
      "Still offline",
      expect.objectContaining({ id: "bot-action-error" }),
    ),
  );
  expect(screen.queryByText("Still offline")).not.toBeInTheDocument();
  lastToastAction().onClick(new MouseEvent("click"));
  await waitFor(() => expect(retry).toHaveBeenNthCalledWith(2, botId, "m4"));
});

test("a rejected send followed by a failed refresh offers only the send retry", async () => {
  const { send, submit } = await openChat();
  const messages = vi.mocked(testDevice.api.getBotMessages);
  messages.mockClear().mockRejectedValue(new Error("Refresh failed"));
  send.mockRejectedValue(new Error("Offline"));

  await fireEvent.click(submit);
  await waitFor(() => expect(messages).toHaveBeenCalled());
  expect(toast.error).toHaveBeenCalledExactlyOnceWith(
    "Offline",
    expect.objectContaining({ id: "bot-action-error" }),
  );
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

test("a cancelled send keeps the draft available without an error prompt", async () => {
  const { send, submit, scope, draft } = await openChat();
  send.mockRejectedValue(new DOMException("signal is aborted without reason", "AbortError"));
  await userEvent.type(screen.getByRole("textbox"), "Keep my draft");

  await fireEvent.click(submit);
  await waitFor(() => expect(submit).toBeEnabled());
  expect(send).toHaveBeenCalledOnce();
  expect(screen.getByRole("textbox")).toHaveTextContent("Keep my draft");
  expect(await loadUploadRecords(scope, draft)).toHaveLength(1);
  expect(toast.error).not.toHaveBeenCalled();
});

test("reloads the Bot while processing and lets the user retry a failed reload", async () => {
  const reload = vi
    .spyOn(testDevice.api, "reloadBot")
    .mockRejectedValueOnce(new Error("Connection closed"))
    .mockResolvedValueOnce();
  const { botId, send, scope, draft } = await openChat([], { kind: "processing" });
  const editor = screen.getByRole("textbox");
  expect(screen.queryByRole("button", { name: "Chat actions" })).not.toBeInTheDocument();
  await userEvent.type(editor, "/reload");
  await userEvent.keyboard("{Enter}");
  await waitFor(() => expect(toast.error).toHaveBeenCalledOnce());
  expect(editor).toHaveTextContent("/reload");
  await userEvent.keyboard("{Enter}");
  await waitFor(() => expect(toast.success).toHaveBeenCalledOnce());
  expect(reload).toHaveBeenNthCalledWith(2, botId);
  expect(editor.textContent).toBe("");
  expect(send).not.toHaveBeenCalled();
  expect(await loadUploadRecords(scope, draft)).toHaveLength(1);
});
