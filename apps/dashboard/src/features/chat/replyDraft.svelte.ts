import { uploadMessage } from "$lib/uploads/message";
import type { DeviceSecret } from "../../api/types";
import { createInputHistory } from "./inputHistory";
import { createSecretReview } from "./secretReview.svelte";

export class ReplyDraft {
  value = $state("");
  sending = $state(false);
  secrets = $state<DeviceSecret[]>([]);
  input: HTMLTextAreaElement | null = null;
  readonly history;
  readonly review = createSecretReview(this, () => this);

  constructor(deviceId: string, messageId: string) {
    this.history = createInputHistory(deviceId, "reply:" + messageId);
  }

  addSecret(secret: DeviceSecret) {
    this.secrets = this.secrets.filter((item) => item.path !== secret.path);
    this.secrets.push(secret);
  }

  oninput = (event: Event) => {
    if ((event as InputEvent).inputType === "insertFromPaste") {
      this.value = (event.currentTarget as HTMLTextAreaElement).value;
      this.review.reviewSecrets();
    }
  };

  onblur = () => {
    if (!this.review.detected) this.history.blur(this.value);
  };

  prepareSend() {
    if (this.sending || !this.value.trim() || this.review.reviewSecrets()) return;
    this.sending = true;
    return this.secrets.length
      ? uploadMessage(
          this.value,
          [],
          this.secrets.map((secret) => ({
            path: secret.path,
            label: secret.name,
            masked: secret.masked_preview,
          })),
        )
      : this.value;
  }
}
