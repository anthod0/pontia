import { toast } from "svelte-sonner";
import { isAbortError } from "../../api/errors";

export function showCoworkError(error: unknown) {
  if (!isAbortError(error)) toast.error(String(error));
}
