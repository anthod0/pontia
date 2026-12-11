import { toast } from "svelte-sonner";
import { isAbortError } from "../../api/errors";

export function showCoworkError(error: unknown) {
  if (error instanceof Error && error.message === "secret_detected") {
    toast.error("Secret detected. Remove it before sharing this text.");
    return;
  }
  if (!isAbortError(error)) toast.error(String(error));
}
