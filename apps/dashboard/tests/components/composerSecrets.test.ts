import MobileBotReplySheet from "../../src/views/mobile/bots/MobileBotReplySheet.svelte";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import MessageComposer from "../../src/components/chat/MessageComposer.svelte";
import MobileMessageComposer from "../../src/views/mobile/chat/MobileMessageComposer.svelte";
import { testDevice } from "../deviceFixture";

const key = "sk-0123456789abcdefghijkl";
const token = "ghp_abcdefghijkl0123456789";

beforeEach(() => {
  vi.spyOn(testDevice.api, "listSecrets").mockResolvedValue({ secrets: [], next_cursor: null });
});
afterEach(() => vi.restoreAllMocks());

async function paste(text: string) {
  await fireEvent.paste(screen.getByRole("textbox"), {
    clipboardData: {
      files: [],
      types: ["text/plain"],
      getData: (type: string) => (type === "text/plain" ? text : ""),
    },
  });
}

test("mobile topic paste reviews the complete draft and dismissal keeps it for send", async () => {
  const onSubmit = vi.fn().mockResolvedValue(true);
  render(MobileMessageComposer, {
    draftId: "bot:one:topic:two",
    value: "BUILD_KEY=",
    commands: [],
    busy: false,
    submitDisabled: false,
    onSubmit,
  });
  const send = await screen.findByRole("button", { name: "Send" });
  await waitFor(() => expect(send).toBeEnabled());
  await paste(key);
  expect(screen.getByLabelText("Name")).toHaveValue("BUILD_KEY");
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());
  await fireEvent.click(send);
  expect(onSubmit).toHaveBeenCalledWith("BUILD_KEY=" + key);
});

test("reviews restored and typed text only on submit, and scans again after edits", async () => {
  const onSubmit = vi.fn();
  const { rerender } = render(MessageComposer, { draftId: "session:one", value: key, onSubmit });
  const send = await screen.findByRole("button", { name: "Send" });
  await waitFor(() => expect(send).toBeEnabled());
  const editor = screen.getByRole("textbox");
  await userEvent.type(editor, " hello ");
  expect(testDevice.api.listSecrets).not.toHaveBeenCalled();
  await fireEvent.click(send);
  expect(screen.getByLabelText("Value", { exact: true })).toHaveValue(key);
  await fireEvent.click(screen.getByRole("button", { name: "Keep original text" }));
  await rerender({ value: "" });
  await userEvent.type(editor, token);
  expect(screen.queryByLabelText("Name")).toBeNull();
  await fireEvent.click(send);
  expect(screen.getByLabelText("Value", { exact: true })).toHaveValue(token);
  expect(onSubmit).not.toHaveBeenCalled();
});

test("saving a pasted secret cannot rewrite or attach to a changed draft", async () => {
  vi.spyOn(testDevice.api, "saveSecret").mockResolvedValue({
    name: "API_KEY",
    path: "/device/secrets/API_KEY",
    masked_preview: "*******",
    created_at: "",
    updated_at: "",
  });
  const onSubmit = vi.fn();
  const { rerender } = render(MessageComposer, { draftId: "new:one", value: "", onSubmit });
  await paste(key);
  const save = await screen.findByRole("button", { name: "Save", exact: true });
  await rerender({ value: "updated text" });
  await fireEvent.click(save);
  const send = await screen.findByRole("button", { name: "Send" });
  await fireEvent.click(send);
  expect(onSubmit).toHaveBeenCalledWith("updated text", "immediate");
});

test("dialog focus does not save a pasted draft", async () => {
  render(MessageComposer, { draftId: "session:one", value: "", onSubmit: vi.fn() });
  const editor = screen.getByRole("textbox");
  editor.focus();
  await paste(key);
  await screen.findByLabelText("Name");
  await fireEvent.blur(editor);
  expect(localStorage.getItem("pontia.inputHistory:local")).toBeNull();
});

function renderReply() {
  const message = {
    id: "one",
    kind: "user_input",
    status: "normal",
    content: "hello",
    created_at: "",
  } as const;
  const onsubmit = vi.fn().mockResolvedValue(message);
  render(MobileBotReplySheet, { open: true, message, onsubmit });
  return onsubmit;
}

test("inline reply reviews a paste before blur and sends the saved reference", async () => {
  const onsubmit = renderReply();
  vi.spyOn(testDevice.api, "saveSecret").mockResolvedValue({
    name: "API_KEY",
    path: "/device/secrets/API_KEY",
    masked_preview: "*******",
    created_at: "",
    updated_at: "",
  });
  const input = await screen.findByRole("textbox");
  await fireEvent.input(input, { target: { value: key }, inputType: "insertFromPaste" });
  const save = await screen.findByRole("button", { name: "Save", exact: true });
  await fireEvent.blur(input);
  expect(localStorage.getItem("pontia.inputHistory:local")).toBeNull();
  await waitFor(() => expect(save).toBeEnabled());
  await fireEvent.click(save);
  await waitFor(() => expect(input).toHaveValue("*******"));
  await fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(onsubmit).toHaveBeenCalledWith(
    expect.stringContaining("/device/secrets/API_KEY"),
    expect.anything(),
  );
  expect(onsubmit.mock.calls[0][0]).not.toContain(key);
});

test("inline reply checks typed secrets and masks history even when kept", async () => {
  const onsubmit = renderReply();
  const input = await screen.findByRole("textbox");
  await fireEvent.input(input, { target: { value: token } });
  const send = screen.getByRole("button", { name: "Send" });
  await fireEvent.click(send);
  expect(onsubmit).not.toHaveBeenCalled();
  await fireEvent.click(await screen.findByRole("button", { name: "Keep original text" }));
  await fireEvent.click(send);
  expect(onsubmit).toHaveBeenCalledWith(token, expect.anything());
  expect(JSON.parse(localStorage.getItem("pontia.inputHistory:local")!)).toEqual([
    { text: "*******" },
  ]);
});
