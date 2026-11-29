import { writable } from "svelte/store";
import { readStoredWith, writeStored } from "./storage";

export type FontSizePreference = "small" | "medium" | "large";

const storageKey = "pontia.fontSize";
const preference = writable<FontSizePreference>(
  readStoredWith(storageKey, (saved) =>
    saved === "small" || saved === "medium" || saved === "large" ? saved : undefined,
  ) ?? "medium",
);

export const fontSizePreference = {
  subscribe: preference.subscribe,
  set(next: FontSizePreference): void {
    writeStored(storageKey, next);
    preference.set(next);
  },
};

export function applyFontSize(size: FontSizePreference): void {
  document.documentElement.dataset.fontSize = size;
}
