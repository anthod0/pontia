import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, onTestFinished, expect, test, vi } from "vitest";
import { tick } from "svelte";
import MessageComposer from "../../src/components/chat/MessageComposer.svelte";
import MobileMessageComposer from "../../src/views/mobile/chat/MobileMessageComposer.svelte";
import VoiceSettingsSection from "../../src/components/settings/VoiceSettingsSection.svelte";
import { shortcuts } from "$lib/shortcuts/store.svelte";
import { languagePreference } from "$lib/i18n";
import { dispatchShortcut } from "$lib/shortcuts/dispatch";
import * as overlays from "$lib/mobile/overlayStack.svelte";
import * as cache from "$lib/voice/cache";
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
  vi.mocked(openMicrophone).mockClear();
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
  vi.useRealTimers();
  window.removeEventListener("keydown", dispatchShortcut);
  voiceActivity.language = undefined;
  keys.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});
const button = (name: string) => screen.getByRole("button", { name });
const toggle = () => fireEvent.keyDown(window, { key: "Alt", code: "AltRight", altKey: true });
const transcript = { type: "transcript", text: { committed: "hello", partial: " there" } } as const;

function cacheModels() {
  for (const asset of [...baseAssets, packFor("zh")!]) keys.add(asset.key);
}

test.each([false, true])(
  "missing models open setup without requesting the mic (mobile %s)",
  async (mobile) => {
    if (mobile)
      render(MobileMessageComposer, {
        value: "",
        draftId: "test",
        commands: [],
        busy: false,
        submitDisabled: false,
        onSubmit: vi.fn(),
      });
    else render(MessageComposer, { value: "", onSubmit: vi.fn() });
    await fireEvent.click(button("Set up voice input"));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Choose a language pack")).toBeVisible();
    expect(openMicrophone).not.toHaveBeenCalled();
    const install = vi.spyOn(cache, "downloadVoiceModels").mockImplementation(async () => {
      cacheModels();
    });
    await fireEvent.click(within(dialog).getByRole("button", { name: /Download ·/ }));
    expect(install).toHaveBeenCalledOnce();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(openMicrophone).not.toHaveBeenCalled();
    await fireEvent.click(await screen.findByRole("button", { name: "Voice input" }));
    expect(worker.postMessage).toHaveBeenCalledWith(
      expect.objectContaining({ type: "start", language: "zh" }),
      [],
    );
    expect(openMicrophone).toHaveBeenCalledOnce();
  },
);

test("a pack without the engine opens setup from the menu", async () => {
  keys.add(packFor("zh")!.key);
  render(MessageComposer, { draftId: "test", value: "", onSubmit: vi.fn() });
  await waitFor(() => expect(button("Add")).toBeEnabled());
  await userEvent.click(button("Add"));
  await userEvent.click(await screen.findByRole("menuitem", { name: /Set up voice input/ }));
  expect(await screen.findByRole("button", { name: /Download · 7.4 MB/ })).toBeVisible();
  expect(openMicrophone).not.toHaveBeenCalled();
});

test("shortcut opens setup when only the engine is cached", async () => {
  for (const asset of baseAssets) keys.add(asset.key);
  render(MessageComposer, { value: "", onSubmit: vi.fn() });
  await toggle();
  expect(await screen.findByRole("dialog")).toBeVisible();
  expect(openMicrophone).not.toHaveBeenCalled();
});

test.each([false, true])(
  "Enter only stops recording and never submits (mobile %s)",
  async (mobile) => {
    cacheModels();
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
    await fireEvent.click(await screen.findByRole("button", { name: "Voice input" }));
    const stop = button("Stop voice input");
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
    expect(screen.queryByRole("button", { name: "Voice input" })).toBeNull();
    await toggle();
    expect(openMicrophone).toHaveBeenCalledOnce();
    expect(editor.textContent).toBe("Hello there.");
    await fireEvent.keyDown(editor, { key: "z", code: "KeyZ", ctrlKey: true });
    expect(editor.textContent).toBe("");
    expect(await screen.findByRole("button", { name: "Voice input" })).toBeEnabled();
  },
);

test.each([false, true])(
  "typed drafts block voice buttons, menu and shortcut (mobile %s)",
  async (mobile) => {
    cacheModels();
    const props = { value: "draft", draftId: "test", onSubmit: vi.fn() };
    if (mobile) {
      const stack = new overlays.MobileOverlayStack();
      vi.spyOn(stack, "open").mockReturnValue("add");
      vi.spyOn(overlays, "useMobileStack").mockReturnValue(stack);
      render(MobileMessageComposer, { ...props, commands: [], busy: false, submitDisabled: false });
    } else render(MessageComposer, props);
    await waitFor(() => expect(button("Add")).toBeEnabled());
    await toggle();
    expect(openMicrophone).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByRole("button", { name: /voice input/i })).toBeNull();
    await userEvent.click(button("Add"));
    const menu = await screen.findByRole(mobile ? "dialog" : "menu");
    expect(within(menu).queryByText(/voice input/i)).toBeNull();
  },
);

test("whitespace blocks voice setup until cleared", async () => {
  const composer = render(MessageComposer, { value: " ", onSubmit: vi.fn() });
  await toggle();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByRole("button", { name: "Set up voice input" })).toBeNull();
  await composer.rerender({ value: "" });
  expect(button("Set up voice input")).toBeEnabled();
});

test("voice menu overrides interrupt until recording finishes", async () => {
  cacheModels();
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
  expect(menu).toHaveTextContent("Right Alt");
  await user.click(menu);
  expect(button("Stop voice input")).toBeEnabled();
  await fireEvent.click(button("Stop voice input"));
  await worker.emit({ type: "complete", text: { committed: "", partial: "" } });
  expect(button("Interrupt agent")).toBeEnabled();
});

test("permission refusal offers an explanation and retry", async () => {
  cacheModels();
  vi.mocked(openMicrophone).mockRejectedValueOnce(new DOMException("blocked", "NotAllowedError"));
  render(MessageComposer, { value: "", onSubmit: vi.fn() });
  await fireEvent.click(await screen.findByRole("button", { name: "Voice input" }));
  await userEvent.click(button("Can't use the microphone"));
  await userEvent.click(await screen.findByRole("button", { name: "Retry" }));
  expect(button("Stop voice input")).toBeEnabled();
});

test("voice settings share shortcut recording and restore defaults", async () => {
  onTestFinished(() => shortcuts.reset());
  render(VoiceSettingsSection);
  const record = button("Change shortcut for Start or stop voice input");
  await fireEvent.click(record);
  await fireEvent.keyDown(record, { code: "KeyY", altKey: true });
  expect(shortcuts.label("toggleVoiceInput")).toBe("Alt+Y");
  await fireEvent.click(button("Restore default for Start or stop voice input"));
  expect(shortcuts.changed("toggleVoiceInput")).toBe(false);
});

test.each([
  ["en", "Chinese", "Add language"],
  ["zh-CN", "中文", "添加语言"],
  ["ja", "中国語", "言語を追加"],
] as const)("voice settings localize pack names in %s", async (locale, name, add) => {
  languagePreference.set(locale);
  onTestFinished(() => languagePreference.set("system"));
  cacheModels();
  render(VoiceSettingsSection);
  expect(await screen.findByText(name)).toBeVisible();
  expect(screen.getAllByText("中文")).toHaveLength(1);
  expect(button(add)).toBeEnabled();
});

test("setup waits for confirmation and includes the engine in the first download", async () => {
  const install = vi
    .spyOn(cache, "downloadVoiceModels")
    .mockImplementation(async () => cacheModels());
  render(VoiceSettingsSection);
  await userEvent.click(await screen.findByRole("button", { name: "Choose a language pack" }));
  await userEvent.click(await screen.findByText("Chinese"));
  expect(install).not.toHaveBeenCalled();
  await userEvent.click(button("Download · 44.7 MB"));
  expect(install.mock.calls[0][0]).toEqual(packFor("zh"));
  expect(await screen.findByRole("button", { name: "Add language" })).toBeEnabled();
});

test("adding a language searches browser matches, starts immediately and locks changes", async () => {
  cacheModels();
  const install = vi
    .spyOn(cache, "downloadVoiceModels")
    .mockImplementation((_pack, signal, update) => {
      update(1e6, 4e6);
      return new Promise((_, reject) =>
        signal.addEventListener("abort", () => reject(signal.reason)),
      );
    });
  render(VoiceSettingsSection);
  const add = await screen.findByRole("button", { name: "Add language" });
  await userEvent.click(add);
  const search = await screen.findByRole("searchbox");
  expect(screen.getByText("Matches your browser languages")).toBeVisible();
  expect(
    within(screen.getByRole("group", { name: "Add language" })).getAllByRole("button")[0],
  ).toHaveTextContent("English");
  for (const term of ["French", "Deutsch", "fr de"]) {
    await fireEvent.input(search, { target: { value: term } });
    expect(screen.getByText("French · German")).toBeVisible();
  }
  await userEvent.click(screen.getByText("French · German"));
  expect(install.mock.calls[0][0]).toEqual(packFor("fr"));
  await waitFor(() => expect(screen.queryByRole("searchbox")).toBeNull());
  expect(screen.getByText("25%")).toBeVisible();
  expect(add).toBeDisabled();
  expect(button("Clear all")).toBeDisabled();
  expect(button("Delete Chinese language pack")).toBeDisabled();
  await fireEvent.click(button("Cancel"));
  await waitFor(() => expect(add).toBeEnabled());
  expect(screen.queryByRole("progressbar")).toBeNull();
});

test("a missing engine can be repaired and a failed download dismissed", async () => {
  keys.add(packFor("zh")!.key);
  keys.add(baseAssets[0].key);
  const install = vi.spyOn(cache, "downloadVoiceModels").mockRejectedValue(new Error());
  render(VoiceSettingsSection);
  await fireEvent.click(await screen.findByRole("button", { name: "Download · 6.5 MB" }));
  expect(install.mock.calls[0][0]).toBeUndefined();
  expect(await screen.findByRole("alert")).toBeVisible();
  await fireEvent.click(button("Retry"));
  expect(install).toHaveBeenCalledTimes(2);
  await fireEvent.click(button("Close"));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("pack removal keeps the shared engine until clear all is confirmed", async () => {
  const zh = packFor("zh")!;
  for (const asset of [...baseAssets, zh]) keys.add(asset.key);
  render(VoiceSettingsSection);
  expect(
    await screen.findByText("44.7 MB used, including 7.4 MB for the speech engine"),
  ).toBeVisible();
  voiceActivity.language = "zh";
  await tick();
  expect(screen.getByText("In use")).toBeVisible();
  const remove = button("Delete Chinese language pack");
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
  expect(await screen.findByRole("button", { name: /^Download · / })).toBeEnabled();
  expect(keys.size).toBe(0);
  expect(screen.queryByRole("button", { name: "Clear all" })).toBeNull();
});

test("leaving a draft stores only committed speech in its history", async () => {
  cacheModels();
  const component = render(MessageComposer, {
    value: "",
    draftId: "first",
    onSubmit: vi.fn(),
  });
  await toggle();
  await waitFor(() => expect(worker.postMessage).toHaveBeenCalled());
  await worker.emit(transcript);
  await component.rerender({ draftId: "second", value: "next" });
  expect(worker.terminate).toHaveBeenCalled();
  expect(screen.getByRole("textbox")).toHaveTextContent("next");
  const key = Object.keys(localStorage).find((key) => key.includes("inputHistory"))!;
  expect(JSON.parse(localStorage.getItem(key)!)).toContainEqual({
    draft: "first",
    text: "hello",
  });
});

test("A local language change replaces provisional text", async () => {
  cacheModels();
  const onSubmit = vi.fn();
  render(MessageComposer, { value: "", onSubmit });
  await toggle();
  await waitFor(() => expect(worker.postMessage).toHaveBeenCalled());
  await worker.emit(transcript);
  await worker.emit({ type: "transcript", text: { committed: "打开", partial: "文档" } });
  await worker.emit({ type: "ready", language: "zh" });
  const editor = screen.getByRole("textbox");
  expect(editor.textContent).toBe("打开文档");
  await fireEvent.click(button("Stop voice input"));
  await worker.emit({ type: "complete", text: { committed: "打开文档。", partial: "" } });
  await fireEvent.keyDown(editor, { key: "Enter", repeat: true });
  expect(onSubmit).not.toHaveBeenCalled();
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(onSubmit).toHaveBeenCalledWith("打开文档。", "immediate");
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

test("setup shows progress, retries and cancels without recording", async () => {
  const network = vi
    .fn()
    .mockResolvedValueOnce(new Response(null, { status: 503 }))
    .mockImplementationOnce(
      (_url, { signal }) =>
        new Promise((_, reject) => signal.addEventListener("abort", () => reject(signal.reason))),
    );
  vi.stubGlobal("fetch", network);
  render(MessageComposer, { value: "", onSubmit: vi.fn() });
  await fireEvent.click(button("Set up voice input"));
  await fireEvent.click(await screen.findByRole("button", { name: /Download ·/ }));
  await fireEvent.click(await screen.findByRole("button", { name: /Retry ·/ }));
  expect(await screen.findByRole("progressbar")).toBeVisible();
  await fireEvent.click(button("Cancel"));
  expect(network.mock.calls[1][1].signal.aborted).toBe(true);
  expect(openMicrophone).not.toHaveBeenCalled();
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
  await fireEvent.click(await screen.findByRole("button", { name: /^Download · / }));
  await fireEvent.click(await screen.findByRole("button", { name: /^Retry · / }));
  await waitFor(() => expect(network).toHaveBeenCalledTimes(2));
  await fireEvent.click(button("Cancel"));
  await waitFor(() => expect(screen.getByRole("button", { name: /^Download · / })).toBeEnabled());
  expect(network.mock.calls[1][1].signal.aborted).toBe(true);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(openMicrophone).not.toHaveBeenCalled();
});

async function renderVoice(mobile = false) {
  cacheModels();
  const onSubmit = vi.fn();
  const props = { value: "", draftId: mobile ? "hold-mobile" : "hold-desktop", onSubmit };
  if (mobile)
    render(MobileMessageComposer, { ...props, commands: [], busy: false, submitDisabled: false });
  else render(MessageComposer, props);
  await waitFor(() => expect(button("Add")).toBeEnabled());
  const mic = await screen.findByRole("button", { name: "Voice input" });
  Object.defineProperty(mic, "setPointerCapture", { value: vi.fn() });
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const pointer = (type: string, clientY = 125) =>
    fireEvent(
      mic,
      new PointerEvent(type, {
        pointerId: 7,
        isPrimary: true,
        bubbles: true,
        clientY,
        pointerType: mobile ? "touch" : "mouse",
      }),
    );
  return { onSubmit, pointer, editor: screen.getByRole("textbox") };
}

const finalResult = { type: "complete", text: { committed: "Final", partial: " words" } } as const;
const keyUp = () => fireEvent.keyUp(window, { key: "Alt", code: "AltRight" });

test.each([false, true])(
  "short press records from down and keeps dictation editable (mobile %s)",
  async (mobile) => {
    const { pointer, editor, onSubmit } = await renderVoice(mobile);
    await pointer("pointerdown");
    expect(openMicrophone).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(300);
    await pointer("pointerup");
    await fireEvent.click(button("Stop voice input"), { detail: 1 });
    await vi.advanceTimersByTimeAsync(100);
    expect(screen.queryByText("Release to send")).toBeNull();
    await fireEvent.click(button("Stop voice input"));
    await worker.emit(finalResult);
    expect(editor).toHaveTextContent("Final words");
    expect(onSubmit).not.toHaveBeenCalled();
  },
);

test("sliding up and releasing cancels mobile recording", async () => {
  const { pointer, editor, onSubmit } = await renderVoice(true);
  await pointer("pointerdown");
  await vi.advanceTimersByTimeAsync(301);
  await worker.emit(transcript);
  expect(screen.getByText("Release to send")).toBeVisible();
  await pointer("pointermove", -10);
  expect(screen.getByText("Release to cancel")).toBeVisible();
  await pointer("pointerup", -10);
  expect(worker.terminate).toHaveBeenCalledOnce();
  await worker.emit(finalResult);
  expect(editor.textContent).toBe("");
  expect(onSubmit).not.toHaveBeenCalled();
});

test("sliding back and releasing sends the final words on mobile", async () => {
  const { pointer, onSubmit } = await renderVoice(true);
  const vibrate = vi.fn();
  Object.defineProperty(navigator, "vibrate", { value: vibrate, configurable: true });
  onTestFinished(() => {
    Reflect.deleteProperty(navigator, "vibrate");
  });
  await pointer("pointerdown");
  await vi.advanceTimersByTimeAsync(301);
  await worker.emit(transcript);
  await pointer("pointermove", -10);
  await pointer("pointermove", -20);
  await pointer("pointermove");
  expect(vibrate).toHaveBeenCalledTimes(2);
  expect(vibrate).toHaveBeenCalledWith(8);
  await pointer("pointerup");
  expect(worker.postMessage).toHaveBeenLastCalledWith({ type: "stop" }, []);
  expect(onSubmit).not.toHaveBeenCalled();
  await worker.emit(finalResult);
  expect(onSubmit).toHaveBeenCalledExactlyOnceWith("Final words");
});

test("releasing a desktop hold fills the editor and waits for Enter", async () => {
  const { pointer, editor, onSubmit } = await renderVoice();
  await pointer("pointerdown");
  await vi.advanceTimersByTimeAsync(301);
  await worker.emit(transcript);
  expect(screen.getByText("Release to stop")).toBeVisible();
  await pointer("pointerup", -10);
  expect(worker.postMessage).toHaveBeenLastCalledWith({ type: "stop" }, []);
  await worker.emit(finalResult);
  expect(editor).toHaveTextContent("Final words");
  expect(onSubmit).not.toHaveBeenCalled();
  await fireEvent.keyDown(editor, { key: "Enter" });
  expect(onSubmit).toHaveBeenCalledExactlyOnceWith("Final words", "immediate");
});

test("only standalone Right Alt starts voice input and suppresses the browser default", async () => {
  await renderVoice();
  for (const extra of [
    { code: "AltLeft" },
    { code: "KeyV", key: "v" },
    { shiftKey: true },
    { ctrlKey: true },
    { metaKey: true },
    { repeat: true },
  ]) {
    await fireEvent.keyDown(window, { key: "Alt", code: "AltRight", altKey: true, ...extra });
  }
  expect(openMicrophone).not.toHaveBeenCalled();
  const event = new KeyboardEvent("keydown", {
    code: "AltRight",
    key: "Alt",
    altKey: true,
    cancelable: true,
  });
  await fireEvent(window, event);
  expect(event.defaultPrevented).toBe(true);
  expect(openMicrophone).toHaveBeenCalledOnce();
});

test("short Right Alt toggles dictation", async () => {
  const { editor, onSubmit } = await renderVoice();
  await toggle();
  await keyUp();
  await vi.advanceTimersByTimeAsync(350);
  await toggle();
  await keyUp();
  await worker.emit(finalResult);
  expect(editor).toHaveTextContent("Final words");
  expect(onSubmit).not.toHaveBeenCalled();
});

test.each(["release", "alt", "button", "empty"])("held Right Alt ends via %s", async (end) => {
  const { editor, onSubmit } = await renderVoice();
  await toggle();
  await vi.advanceTimersByTimeAsync(301);
  await worker.emit(transcript);
  expect(screen.getByText("Release to stop")).toBeVisible();
  if (end === "button") await fireEvent.click(button("Cancel"));
  if (end === "alt") {
    await fireEvent.keyUp(window, { key: "Alt", code: "AltLeft" });
    expect(screen.getByText("Release to stop")).toBeVisible();
  }
  await keyUp();
  await worker.emit(
    end === "empty" ? { type: "complete", text: { committed: "  ", partial: "" } } : finalResult,
  );
  expect(onSubmit).not.toHaveBeenCalled();
  expect(editor.textContent).toBe(end === "release" || end === "alt" ? "Final words" : "");
});

test("losing pointer capture discards an interrupted hold", async () => {
  const { pointer, onSubmit, editor } = await renderVoice(true);
  await pointer("pointerdown");
  await vi.advanceTimersByTimeAsync(301);
  await worker.emit(transcript);
  await pointer("lostpointercapture");
  await pointer("pointerup");
  await worker.emit(finalResult);
  expect(worker.terminate).toHaveBeenCalledOnce();
  expect(editor.textContent).toBe("");
  expect(onSubmit).not.toHaveBeenCalled();
});
