import { onDestroy } from "svelte";
import { downloadVoiceModels } from "./cache";
import { packFor, type Asset } from "./models";

export const voiceActivity = $state<{ language?: string; revision: number }>({ revision: 0 });

export function createVoiceDownload() {
  let controller = $state<AbortController>();
  let progress = $state({ loaded: 0, total: 0 });
  let target = $state.raw<Asset>();
  let downloadFailed = $state(false);

  onDestroy(() => controller?.abort());

  async function install(pack?: Asset) {
    if (controller || voiceActivity.language) return;
    target = pack;
    downloadFailed = false;
    progress = { loaded: 0, total: 0 };
    const request = new AbortController();
    controller = request;
    try {
      await downloadVoiceModels(pack, request.signal, (loaded, total) => {
        progress = { loaded, total };
      });
      return !request.signal.aborted;
    } catch {
      downloadFailed = !request.signal.aborted;
    } finally {
      controller = undefined;
      voiceActivity.revision++;
    }
  }

  return {
    install,
    cancel: () => controller?.abort(),
    reset: () => {
      downloadFailed = false;
    },
    get active() {
      return !!controller;
    },
    get failed() {
      return downloadFailed;
    },
    get progress() {
      return progress;
    },
    get target() {
      return target;
    },
  };
}

function languageName(code: string) {
  return new Intl.DisplayNames([code], { type: "language" }).of(code) ?? code;
}

export function packName(languages: string[]) {
  return languages.map(languageName).join(" · ");
}

export function megabytes(bytes: number) {
  return (bytes / 1e6).toFixed(1) + " MB";
}

export function inUse(key: string) {
  return !!voiceActivity.language && packFor(voiceActivity.language)?.key === key;
}
