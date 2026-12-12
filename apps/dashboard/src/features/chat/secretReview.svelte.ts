import type { DeviceSecret } from "../../api/types";
import { nextDetectedSecret } from "./detectedSecret";

type SecretDraft = { addSecret(secret: DeviceSecret): void };

export function createSecretReview(options: { value: string }, getDraft: () => SecretDraft | null) {
  let detected = $state<ReturnType<typeof nextDetectedSecret>>(null);
  let reviewedText: string | undefined;
  let reviewedEnd = 0;
  let reviewedDraft: SecretDraft | null;
  function reviewSecrets() {
    if (detected) return true;
    const uploads = getDraft();
    if (!uploads) return false;
    if (options.value !== reviewedText || uploads !== reviewedDraft) reviewedEnd = 0;
    reviewedText = options.value;
    reviewedDraft = uploads;
    detected = nextDetectedSecret(options.value, reviewedEnd);
    return !!detected;
  }

  function finishReview(secret?: DeviceSecret) {
    const uploads = getDraft();
    if (uploads && detected && uploads === reviewedDraft && options.value === reviewedText) {
      if (secret) {
        uploads.addSecret(secret);
        options.value =
          options.value.slice(0, detected.start) +
          secret.masked_preview +
          options.value.slice(detected.end);
        reviewedText = options.value;
        reviewedEnd = detected.start + secret.masked_preview.length;
      } else {
        reviewedEnd = detected.end;
      }
    }
    detected = null;
  }

  return {
    get detected() {
      return detected;
    },
    reviewSecrets,
    finishReview,
    reset() {
      reviewedText = undefined;
    },
  };
}
