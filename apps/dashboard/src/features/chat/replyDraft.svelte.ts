import { navigateReplyHistory } from "./replyInputHistory";
import { promptValueAfterEnter } from "$lib/promptEnterBehavior";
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

  keydown(event: KeyboardEvent, cancel: () => void, submit?: () => void) {
    const recalled = navigateReplyHistory(event, this.history);
    if (recalled !== undefined) {
      this.value = recalled;
      return;
    }
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (!this.sending) cancel();
      return;
    }
    // Alt+Enter sends too, as in the chat input.
    if (
      !submit ||
      event.key !== "Enter" ||
      event.shiftKey ||
      event.ctrlKey ||
      event.metaKey ||
      this.sending
    )
      return;
    event.preventDefault();
    const next = event.altKey ? null : promptValueAfterEnter(this.value);
    if (next !== null) this.value = next;
    else submit();
  }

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
