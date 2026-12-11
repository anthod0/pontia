export class ApiError extends Error {
  constructor(
    message: string,
    readonly code: string = "request_failed",
    readonly status: number = 0,
    readonly afterNetworkFailure: boolean = false,
    readonly meta?: Record<string, unknown>,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

// Some transports retain only the browser's message. Match complete cancellation
// messages so service diagnostics mentioning an aborted operation remain visible.
const abortMessages = new Set([
  "aborterror",
  "signal is aborted",
  "signal is aborted without reason",
  "the operation was aborted",
  "this operation was aborted",
  "the user aborted a request",
]);

export function isAbortError(error: unknown): boolean {
  let message = error;
  if (error && typeof error === "object" && "name" in error) {
    if ("status" in error) return false;
    if (error.name === "AbortError") return true;
    if (error.name !== "Error" && error.name !== "TypeError") return false;
    message = "message" in error && error.message;
  }
  if (typeof message !== "string") return false;
  const text = message
    .trim()
    .toLowerCase()
    .replace(/^(?:typeerror|error|aborterror):\s*/, "")
    .replace(/\.$/, "");
  return abortMessages.has(text);
}
