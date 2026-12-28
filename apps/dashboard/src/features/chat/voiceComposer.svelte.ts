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
import { promptTextFromDocument } from "$lib/file-picker/fileMention";
import type { InputHistory } from "./inputHistory";
import {
  insertTranscript,
  previewTranscript,
  transcriptTransaction,
} from "$lib/components/file-picker/voiceTranscript";

export function createVoiceComposer(options: {
  editor: () => Editor | null | undefined;
  history: () => InputHistory | undefined;
  disabled: () => boolean;
  mobile?: boolean;
}) {
  const supported = supportsVoiceInput();
  let state = $state<VoiceState>("idle");
  let at = 1;
  let original: Editor["state"] | undefined;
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
  const engine = new VoiceInput(receive);
  const active = $derived(state === "preparing" || state === "listening" || state === "finalizing");
  const pending = $derived(active || state === "requesting");
  const preview = $derived(
    active
      ? {
          at,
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
    if (editor && !editor.isDestroyed) insertTranscript(editor, at, text);
  }
  function captureCursor() {
    original = options.editor()?.state;
    at = original?.selection.head ?? 1;
  }

  function saveCommitted(history: InputHistory | undefined) {
    if (!history || !original || !committed) return;
    const tr = transcriptTransaction(original, at, committed);
    history.blur(promptTextFromDocument(tr.doc.toJSON()));
  }

  function receive(event: VoiceEvent) {
    switch (event.type) {
      case "state":
        if (pending && ["idle", "inserted", "error", "denied"].includes(event.state)) {
          original = undefined;
          voiceActivity.language = undefined;
          voiceActivity.revision++;
        }
        state = event.state;
        if (state === "preparing") {
          captureCursor();
          focus();
        }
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
      case "complete":
        insert(event.text.committed + event.text.partial);
        focus();
        break;
      case "stopped":
        if (event.reason === "no-speech") toast.info(t("voice.noSpeech"));
        if (event.reason === "background") {
          saveCommitted(options.history());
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
    if (pending) return engine.stop();
    if (!supported || options.disabled() || setup) return;
    if (checking) {
      await checking;
      if (pending || options.disabled() || !options.editor()) return;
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
      if (!event.repeat) toggle();
    });

  $effect(() => {
    if (!pending && state !== "inserted") return;
    function keydown(event: KeyboardEvent) {
      if (!pending && !(event.repeat && event.key === "Enter")) return;
      if (event.key !== "Enter" && event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.key === "Escape") {
        engine.cancel();
        focus();
      } else engine.stop();
    }
    window.addEventListener("keydown", keydown, true);
    return () => window.removeEventListener("keydown", keydown, true);
  });

  $effect(() => {
    const history = options.history();
    return () =>
      untrack(() => {
        if (retryToast !== undefined) toast.dismiss(retryToast);
        if (active) saveCommitted(history);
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
    toggle,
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
      return empty && supported ? "voice" : "send";
    },
  };
}
export type VoiceComposer = ReturnType<typeof createVoiceComposer>;
