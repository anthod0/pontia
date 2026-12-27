import type { VoiceEvent } from "./index";
import { packFor } from "./models";

export type Download = Extract<VoiceEvent, { type: "progress" }>;
export const voiceActivity = $state<{ language?: string; download?: Download; revision: number }>({
  revision: 0,
});

export function languageName(code: string) {
  return new Intl.DisplayNames([code], { type: "language" }).of(code) ?? code;
}

export function packName(languages: string[]) {
  return languages.map(languageName).join(" · ");
}

export function megabytes(bytes: number) {
  return (bytes / 1e6).toFixed(1) + " MB";
}

export function inUse(key: string) {
  return [voiceActivity.language, voiceActivity.download?.language].some(
    (code) => code && packFor(code)?.key === key,
  );
}
