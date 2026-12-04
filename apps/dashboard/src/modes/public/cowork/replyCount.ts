import type { BotMessage } from "../../../api/types";
import type { DeviceRuntime } from "../../../device/runtime";

export async function localReplyCount(
  api: DeviceRuntime["api"],
  localId: string,
  anchor: string,
  signal: AbortSignal,
) {
  const context = await api.getBotMessageContext(localId, anchor, signal);
  const start = context.messages.findIndex((message) => message.id === anchor);
  if (start < 0) return;
  const descendants = context.messages.slice(start + 1);
  const isReply = (message: Pick<BotMessage, "kind" | "status">) =>
    message.kind === "bot_reply" && message.status === "normal";
  if (!context.truncated) return descendants.filter(isReply).length;

  // The context endpoint caps a thread at 50 messages. Check later messages'
  // ancestry on the device, including continuations linked through another input.
  const related = new Set([anchor, ...descendants.map((message) => message.id)]);
  const later: Pick<BotMessage, "id" | "kind" | "status">[] = [];
  let before: string | undefined;
  for (;;) {
    const page = await api.getBotMessages(localId, { before, limit: 100 }, signal);
    const index = page.entries.findIndex((entry) => entry.id === anchor);
    for (let i = page.entries.length - 1; i > index; i--) {
      const entry = page.entries[i];
      if (entry.kind === "user_input" || entry.kind === "bot_reply")
        later.push({ id: entry.id, kind: entry.kind, status: entry.status });
    }
    if (index >= 0) break;
    if (!page.next_before) return;
    before = page.next_before;
  }

  let count = 0;
  for (const message of later.reverse()) {
    if (!related.has(message.id)) {
      const thread = await api.getBotMessageContext(localId, message.id, signal);
      const index = thread.messages.findIndex((row) => row.id === message.id);
      if (index < 0) return;
      if (!thread.messages.slice(0, index).some((row) => related.has(row.id))) {
        // Two truncated contexts may hide their common ancestor. Keep the
        // last confirmed count until the device can establish membership.
        if (thread.truncated) return;
        continue;
      }
      related.add(message.id);
    }
    if (isReply(message)) count++;
  }
  return count;
}
