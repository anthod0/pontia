import type { Editor } from "@tiptap/core";
import { tick, untrack } from "svelte";
import { toast } from "svelte-sonner";
import { translate as t } from "$lib/i18n";
import { registerShortcut } from "$lib/shortcuts/dispatch";
import {
  VoiceInput,
  initialLanguage,
  listVoiceModels,
  packFor,
  supportsVoiceInput,
  type VoiceEvent,
  type VoiceState,
} from "$lib/voice";
import { voiceActivity } from "$lib/voice/models.svelte";
import type { InputHistory } from "./inputHistory";
import { insertTranscript, previewTranscript } from "$lib/components/file-picker/voiceTranscript";

export function createVoiceComposer(options: {
  editor: () => Editor | null | undefined;
  history: () => InputHistory | undefined;
  disabled: () => boolean;
  empty: () => boolean;
  mobile?: { send: (text: string) => void };
}) {
  const supported = supportsVoiceInput();
  let state = $state<VoiceState>("idle");
  const available = $derived(supported && options.empty());
  let committed = $state("");
  let partial = $state("");
  let models = $state.raw<Awaited<ReturnType<typeof listVoiceModels>>>();
  let checking: Promise<void> | undefined;
  let setup = $state(false);
  const language = $derived.by(() => {
    if (!models?.baseReady || !models.languages.length) return;
    const preferred = initialLanguage(navigator.language);
    return models.languages.some((pack) => pack.key === packFor(preferred)?.key)
      ? preferred
      : models.languages[0].languages[0];
  });

  $effect(() => {
    if (!supported) return;
    void voiceActivity.revision;
    const request = listVoiceModels()
      .catch(() => undefined)
      .then((result) => {
        if (checking !== request) return;
        models = result;
        checking = undefined;
      });
    checking = request;
    return () => {
      checking = undefined;
    };
  });
  let seconds = $state(0);
  let level = $state(0);
  let retryToast: string | number | undefined;
  const engine = new VoiceInput(receive, options.empty);
  const active = $derived(state === "preparing" || state === "listening" || state === "finalizing");
  const pending = $derived(active || state === "requesting");
  let press: number | KeyboardEvent | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let holding = $state(false);
  const slide = $state(options.mobile ? { cancelling: false } : undefined);
  let sendOnComplete: ((text: string) => void) | undefined;

  function clearPress() {
    clearTimeout(timer);
    press = undefined;
    holding = false;
    if (slide) slide.cancelling = false;
  }

  function begin(source: number | KeyboardEvent) {
    if (pending || !language || !available || options.disabled() || setup) return toggle();
    press = source;
    timer = setTimeout(() => {
      if (pending) holding = true;
    }, 301);
    return toggle();
  }

  function move(id: number, y: number, top: number) {
    const above = y < top;
    if (!slide || press !== id || !holding || slide.cancelling === above) return;
    slide.cancelling = above;
    navigator.vibrate?.(8);
  }

  function release(source: number | KeyboardEvent) {
    if (press !== source) return;
    if (slide?.cancelling) return engine.cancel();
    const held = holding;
    if (held) sendOnComplete = options.mobile?.send;
    clearPress();
    if (held) engine.stop();
    else if (options.mobile && active) focus();
  }

  const preview = $derived(
    active
      ? {
          committed: committed + (state === "finalizing" ? partial : ""),
          partial: state === "finalizing" ? "" : partial,
        }
      : undefined,
  );

  function focus() {
    void tick().then(() => options.editor()?.view.dom.focus({ preventScroll: true }));
  }
  function insert(text: string) {
    const editor = options.editor();
    if (editor && !editor.isDestroyed && options.empty()) insertTranscript(editor, text);
  }

  function receive(event: VoiceEvent) {
    switch (event.type) {
      case "state":
        if (pending && ["idle", "inserted", "error", "denied"].includes(event.state)) {
          voiceActivity.language = undefined;
          voiceActivity.revision++;
        }
        if (["idle", "error", "denied"].includes(event.state)) {
          clearPress();
          sendOnComplete = undefined;
        }
        state = event.state;
        if (state === "preparing" && (!options.mobile || press === undefined)) focus();
        if (state === "idle") {
          const editor = options.editor();
          if (editor && !editor.isDestroyed) previewTranscript(editor);
        }
        break;
      case "level":
        seconds = Math.floor(event.seconds);
        level = Math.min(1, event.rms * 12);
        break;
      case "ready":
        voiceActivity.language = event.language;
        voiceActivity.revision++;
        break;
      case "transcript":
        committed = event.text.committed;
        partial = event.text.partial;
        break;
      case "complete": {
        const text = event.text.committed + event.text.partial;
        if (sendOnComplete) {
          const send = sendOnComplete;
          sendOnComplete = undefined;
          if (text.trim() && options.empty()) send(text);
        } else {
          if (options.mobile || text.trim()) insert(text);
          focus();
        }
        break;
      }
      case "stopped":
        clearPress();
        if (event.reason === "no-speech") toast.info(t("voice.noSpeech"));
        if (event.reason === "background") {
          if (committed) options.history()?.blur(committed);
          insert(committed);
          engine.cancel();
        }
        break;
      case "error": {
        const device = event.message.match(/^No microphone signal: (.*)$/)?.[1];
        retryToast = toast.error(device ? t("voice.noSound", { device }) : t("voice.inputFailed"), {
          action: {
            label: t("common.retry"),
            onClick: () => {
              if (state !== "error" || options.disabled()) return;
              toggle();
            },
          },
        });
        break;
      }
    }
  }

  async function toggle() {
    if (holding) return engine.cancel();
    if (pending) return engine.stop();
    if (!available || options.disabled() || setup) return;
    if (checking) {
      await checking;
      if (pending || !available || options.disabled() || !options.editor()) return;
    }
    if (!models) {
      toast.error(t("voice.cacheError"));
      voiceActivity.revision++;
      return;
    }
    if (retryToast !== undefined) toast.dismiss(retryToast);
    if (!language) {
      setup = true;
      return;
    }
    committed = partial = "";
    level = seconds = 0;
    voiceActivity.language = language;
    await engine.start(language);
  }

  if (supported && !options.mobile)
    registerShortcut("toggleVoiceInput", (event) => {
      if (!event.repeat) begin(event);
    });

  $effect(() => {
    if (!pending && state !== "inserted") return;
    function keydown(event: KeyboardEvent) {
      if (!pending && !(event.repeat && event.key === "Enter")) return;
      const cancel = options.mobile && event.key === "Escape";
      if (event.key !== "Enter" && !cancel) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (cancel) {
        engine.cancel();
        focus();
      } else engine.stop();
    }
    function keyup(event: KeyboardEvent) {
      if (typeof press !== "object") return;
      if (
        event.code === press.code ||
        (press.code !== "AltRight" && press.getModifierState(event.key))
      )
        release(press);
    }
    function blur() {
      if (press !== undefined) engine.cancel();
    }
    window.addEventListener("keyup", keyup, true);
    window.addEventListener("blur", blur);
    window.addEventListener("keydown", keydown, true);
    return () => {
      window.removeEventListener("keyup", keyup, true);
      window.removeEventListener("blur", blur);
      window.removeEventListener("keydown", keydown, true);
    };
  });

  $effect(() => {
    const history = options.history();
    return () =>
      untrack(() => {
        if (retryToast !== undefined) toast.dismiss(retryToast);
        clearPress();
        if (active && committed) history?.blur(committed);
        if (state !== "idle") engine.cancel();
      });
  });

  const hint = $derived.by(() => {
    if (!pending && !language) return t("voice.setup");
    if (state === "requesting") return t("voice.allowPrompt");
    if (state === "finalizing") return t("voice.finishing");
    return t(active ? "voice.stop" : "voice.start");
  });
  return {
    supported,
    get available() {
      return available;
    },
    toggle,
    begin,
    move,
    release,
    cancelPointer(id: number) {
      if (press === id) engine.cancel();
    },
    get holding() {
      return holding;
    },
    get cancelling() {
      return slide?.cancelling;
    },
    get keyboard() {
      return holding && typeof press === "object";
    },
    get status() {
      switch (state) {
        case "preparing":
        case "listening":
          return t("voice.listening");
        case "inserted":
          return t("voice.inserted");
        case "denied":
          return t("voice.deniedTitle");
        default:
          return "";
      }
    },
    get state() {
      return state;
    },
    get active() {
      return active;
    },
    get pending() {
      return pending;
    },
    get preview() {
      return preview;
    },
    get hint() {
      return hint;
    },
    get level() {
      return level;
    },
    get seconds() {
      return seconds;
    },
    get locked() {
      return !language && !pending;
    },
    get setup() {
      return setup;
    },
    closeSetup() {
      setup = false;
    },
    get models() {
      return models;
    },
    action(empty: boolean, interrupt: boolean) {
      if (pending) return "voice";
      if (empty && interrupt) return "interrupt";
      return empty && available ? "voice" : "send";
    },
  };
}
export type VoiceComposer = ReturnType<typeof createVoiceComposer>;
