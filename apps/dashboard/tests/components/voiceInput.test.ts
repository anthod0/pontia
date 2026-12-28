import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { tick } from "svelte";
import MessageComposer from "../../src/components/chat/MessageComposer.svelte";
import MobileMessageComposer from "../../src/views/mobile/chat/MobileMessageComposer.svelte";
import VoiceSettingsSection from "../../src/components/settings/VoiceSettingsSection.svelte";
import { dispatchShortcut } from "$lib/shortcuts/dispatch";
import { baseAssets, packFor } from "$lib/voice/models";
import { voiceActivity } from "$lib/voice/models.svelte";
import type { VoiceResult } from "$lib/voice/recognition";
import { openMicrophone } from "$lib/voice/microphone";
import { toast } from "svelte-sonner";
import { stubAnchoredPopupLayout } from "./anchoredPopup";

vi.mock("$lib/voice/microphone", () => ({
  supportsVoiceInput: () => true,
  openMicrophone: vi.fn(async () => "Test mic"),
}));
vi.mock("svelte-sonner", () => ({ toast: { success: vi.fn(), error: vi.fn(), dismiss: vi.fn() } }));

const keys = new Set<string>();
let worker: TestWorker;
class TestWorker {
  onmessage!: (message: { data: VoiceResult }) => void;
  postMessage = vi.fn();
  terminate = vi.fn();
  async emit(data: VoiceResult) {
    this.onmessage({ data });
    await tick();
  }
}
beforeEach(() => {
  stubAnchoredPopupLayout();
  Element.prototype.scrollIntoView = vi.fn();
  worker = new TestWorker();
  vi.stubGlobal(
    "Worker",
    vi.fn(function () {
      return worker;
    }),
  );
  vi.stubGlobal("caches", {
    open: async () => ({
      match: async () => undefined,
      keys: async () => Array.from(keys, (url) => ({ url })),
      delete: async (key: string) => keys.delete(key),
    }),
    delete: async () => keys.clear(),
  });
  history.replaceState(null, "", "/dashboard/chat");
  window.addEventListener("keydown", dispatchShortcut);
});
afterEach(() => {
  window.removeEventListener("keydown", dispatchShortcut);
  voiceActivity.language = undefined;
  voiceActivity.download = undefined;
  keys.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});
const button = (name: string) => screen.getByRole("button", { name });
const toggle = () => fireEvent.keyDown(window, { key: "v", code: "KeyV", altKey: true });
const transcript = { type: "transcript", text: { committed: "hello", partial: " there" } } as const;

test("voice tooltip shows only the action and shortcut before the first download", async () => {
  const user = userEvent.setup();
  render(MessageComposer, { value: "", onSubmit: vi.fn() });
  await user.hover(button("Voice input"));
  const tooltip = (await screen.findByText("Voice input")).closest('[data-slot="tooltip-content"]');
  expect(tooltip).toHaveTextContent(/^Voice input\s*Alt\+V$/);
});

test.each([false, true])(
  "Enter only stops recording and never submits (mobile %s)",
  async (mobile) => {
    const onSubmit = vi.fn();
    if (mobile)
      render(MobileMessageComposer, {
        value: "",
        draftId: "test",
        commands: [],
        busy: false,
        submitDisabled: false,
        onSubmit,
      });
    else render(MessageComposer, { value: "", onSubmit });
    const editor = screen.getByRole("textbox");
    await fireEvent.keyDown(editor, { key: "Enter" });
    await fireEvent.click(button("Voice input"));
    const stop = button("Stop voice input");
    expect(stop.querySelector("[stroke-dasharray]")).toBeNull();
    if (!mobile) expect(stop).toHaveTextContent("0:00");
    await worker.emit({ type: "ready", language: "en" });
    await worker.emit(transcript);
    expect(editor).toHaveAttribute("contenteditable", "false");
    expect(editor.querySelector(".text-muted-foreground")).toHaveTextContent("there");
    await fireEvent.keyDown(editor, { key: "Enter" });
    expect(worker.postMessage).toHaveBeenLastCalledWith({ type: "stop" }, []);
    expect(button("Stop voice input")).toBeDisabled();
    await fireEvent.keyDown(editor, { key: "Enter", altKey: true });
    await worker.emit({ type: "complete", text: { committed: "Hello there.", partial: "" } });
    expect(editor).toHaveTextContent("Hello there.");
    await waitFor(() => expect(button("Send")).toBeEnabled());
    expect(onSubmit).not.toHaveBeenCalled();
    await fireEvent.keyDown(editor, { key: "z", code: "KeyZ", ctrlKey: true });
    expect(editor.textContent).toBe("");
  },
);

test("Alt+V appends at cursor, switching mutes the entire preview, Escape cancels finalization", async () => {
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "one three", onSubmit });
  const editor = screen.getByRole("textbox");
  editor.focus();
  window.getSelection()!.collapse(editor.querySelector("p")!.firstChild, 3);
  await fireEvent(document, new Event("selectionchange"));
  await toggle();
  await worker.emit({ type: "ready", language: "en" });
  await worker.emit(transcript);
  expect(editor.textContent).toBe("one hello there three");
  await worker.emit({ type: "switching", language: "zh" });
  expect(button("Stop voice input").querySelector("[stroke-dasharray]")).toBeNull();
  await worker.emit({
    type: "progress",
    language: "zh",
    loaded: 2,
    total: 8,
    packLoaded: 2,
    packBytes: 8,
  });
  expect(button("Stop voice input").querySelector("[stroke-dasharray]")).toHaveAttribute(
    "stroke-dasharray",
    "25 100",
  );
  expect(editor.querySelector(".text-muted-foreground")).toHaveTextContent("hello there");
  await toggle();
  expect(button("Stop voice input")).toBeDisabled();
  await fireEvent.keyDown(window, { key: "Escape" });
  expect(editor.textContent).toBe("one three");
  expect(worker.terminate).toHaveBeenCalled();
  expect(onSubmit).not.toHaveBeenCalled();
});

test("voice menu overrides interrupt until cancelled", async () => {
  const user = userEvent.setup();
  render(MessageComposer, {
    draftId: "test",
    value: "",
    interruptMode: true,
    onInterrupt: vi.fn(),
    onSubmit: vi.fn(),
  });
  expect(button("Interrupt agent")).toBeEnabled();
  await waitFor(() => expect(button("Add")).toBeEnabled());
  await user.click(button("Add"));
  const menu = await screen.findByRole("menuitem", { name: /Voice input/ });
  expect(menu).toHaveTextContent("Alt+V");
  await user.click(menu);
  expect(button("Stop voice input")).toBeEnabled();
  await fireEvent.keyDown(window, { key: "Escape" });
  expect(button("Interrupt agent")).toBeEnabled();
});

test("permission refusal offers an explanation and retry", async () => {
  vi.mocked(openMicrophone).mockRejectedValueOnce(new DOMException("blocked", "NotAllowedError"));
  render(MessageComposer, { value: "", onSubmit: vi.fn() });
  await fireEvent.click(button("Voice input"));
  await userEvent.click(button("Can't use the microphone"));
  await userEvent.click(await screen.findByRole("button", { name: "Retry" }));
  expect(button("Stop voice input")).toBeEnabled();
});

test("voice settings show the browser recognition label without the explanatory paragraph", () => {
  render(VoiceSettingsSection);
  expect(screen.getByText("Recognized in this browser")).toBeVisible();
  expect(screen.queryByText(/Speech is turned into text on this device/)).toBeNull();
});

test("pack removal keeps the shared engine until clear all is confirmed", async () => {
  const zh = packFor("zh")!;
  for (const asset of [...baseAssets, zh]) keys.add(asset.key);
  render(VoiceSettingsSection);
  expect(await screen.findByText("7.4 MB")).toBeVisible();
  expect(screen.getByText("Speech engine").closest('[data-slot="item"]')).toHaveTextContent(
    /^Speech engine\s*7\.4 MB$/,
  );
  voiceActivity.language = "zh";
  await tick();
  const remove = button("Delete 中文 language pack");
  expect(remove).toBeDisabled();
  expect(button("Clear all")).toBeDisabled();
  voiceActivity.language = undefined;
  await fireEvent.click(remove);
  await waitFor(() => expect(keys.size).toBe(baseAssets.length));
  expect(toast.success).toHaveBeenCalledWith(expect.stringContaining("37.2 MB"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  await userEvent.click(button("Clear all"));
  const dialog = await screen.findByRole("alertdialog");
  expect(keys.size).toBe(baseAssets.length);
  await userEvent.click(within(dialog).getByRole("button", { name: "Clear all" }));
  expect(await screen.findByRole("button", { name: "Download Speech engine" })).toBeEnabled();
  expect(keys.size).toBe(0);
  expect(screen.queryByRole("button", { name: "Clear all" })).toBeNull();
});

test("leaving a draft stores only committed speech in its history", async () => {
  const component = render(MessageComposer, {
    value: "original",
    draftId: "first",
    onSubmit: vi.fn(),
  });
  await toggle();
  await worker.emit(transcript);
  await component.rerender({ draftId: "second", value: "next" });
  expect(worker.terminate).toHaveBeenCalled();
  expect(screen.getByRole("textbox")).toHaveTextContent("next");
  const key = Object.keys(localStorage).find((key) => key.includes("inputHistory"))!;
  expect(JSON.parse(localStorage.getItem(key)!)).toContainEqual({
    draft: "first",
    text: "original hello",
  });
});

test("replay replaces provisional text and CJK is inserted without a space", async () => {
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "请", onSubmit });
  await toggle();
  await worker.emit(transcript);
  await worker.emit({ type: "switching", language: "zh" });
  await worker.emit({ type: "replace", text: { committed: "打开", partial: "文档" } });
  await worker.emit({ type: "ready", language: "zh" });
  const editor = screen.getByRole("textbox");
  expect(editor.textContent).toBe("请打开文档");
  await fireEvent.click(button("Stop voice input"));
  await worker.emit({ type: "complete", text: { committed: "打开文档。", partial: "" } });
  await fireEvent.keyDown(editor, { key: "Enter", repeat: true });
  expect(onSubmit).not.toHaveBeenCalled();
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(onSubmit).toHaveBeenCalledWith("请打开文档。", "immediate");
});

test("mobile reserves the empty slot for interrupt and uses send for a draft", async () => {
  const composer = render(MobileMessageComposer, {
    value: "  ",
    draftId: "mobile",
    commands: [],
    busy: false,
    submitDisabled: false,
    onSubmit: vi.fn(),
    onInterrupt: vi.fn(),
  });
  expect(button("Interrupt agent")).toBeEnabled();
  await composer.rerender({ value: "next" });
  expect(button("Send")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Voice input" })).toBeNull();
});

test("settings show pack progress without offering to delete an unfinished pack", async () => {
  voiceActivity.download = {
    type: "progress",
    language: "zh",
    loaded: 1,
    total: 2,
    packLoaded: 1,
    packBytes: 2,
  };
  render(VoiceSettingsSection);
  expect(await screen.findByText(/中文 · Downloading 50%/)).toBeVisible();
  expect(screen.getByRole("progressbar")).toBeVisible();
  expect(screen.queryByRole("button", { name: /Delete/ })).toBeNull();
  expect(button("Download Speech engine")).toBeDisabled();
});

test("settings can retry and cancel a failed download without recording", async () => {
  vi.mocked(openMicrophone).mockClear();
  const network = vi
    .fn()
    .mockResolvedValueOnce(new Response(null, { status: 503 }))
    .mockImplementationOnce(
      (_url, { signal }) =>
        new Promise((_, reject) => {
          signal.addEventListener("abort", () => reject(signal.reason));
        }),
    );
  vi.stubGlobal("fetch", network);
  render(VoiceSettingsSection);
  await fireEvent.click(await screen.findByRole("button", { name: "Download Speech engine" }));
  await fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
  await waitFor(() => expect(network).toHaveBeenCalledTimes(2));
  await fireEvent.click(button("Cancel"));
  await waitFor(() => expect(button("Download Speech engine")).toBeEnabled());
  expect(network.mock.calls[1][1].signal.aborted).toBe(true);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(openMicrophone).not.toHaveBeenCalled();
});
