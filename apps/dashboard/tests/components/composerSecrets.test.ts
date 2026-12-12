import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import MessageComposer from "../../src/components/chat/MessageComposer.svelte";
import MobileMessageComposer from "../../src/views/mobile/chat/MobileMessageComposer.svelte";
import { testDevice } from "../deviceFixture";

const key = "sk-0123456789abcdefghijkl";
const token = "ghp_abcdefghijkl0123456789";

beforeEach(() => {
  vi.spyOn(testDevice.api, "listSecrets").mockResolvedValue([]);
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
