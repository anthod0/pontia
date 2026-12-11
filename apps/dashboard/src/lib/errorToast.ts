import { isAbortError } from "../api/errors";
import { get } from "svelte/store";
import { toast } from "svelte-sonner";
import { t } from "./i18n";

export function showErrorToast(error: unknown, options?: Parameters<typeof toast.error>[1]) {
  if (isAbortError(error)) return;
  const message =
    error && typeof error === "object" && "message" in error && typeof error.message === "string"
      ? error.message
      : String(error ?? "");
  const firstLine = message
    .trim()
    .split(/\r?\n/, 1)[0]
    .replace(/^Error:\s*/, "");
  const limit = /[\u3000-\u9fff]/u.test(firstLine) ? 36 : 80;
  const characters = Array.from(firstLine.slice(0, limit * 2));
  const title =
    characters.length > limit
      ? characters
          .slice(0, limit - 1)
          .join("")
          .trimEnd() + "…"
      : firstLine || get(t)("common.requestFailed");
  toast.error(title, { id: "error-" + title, closeButton: true, ...options });
}
