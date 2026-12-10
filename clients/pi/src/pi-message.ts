function textFromContent(content: unknown): string | undefined {
  if (typeof content === "string") return content;
  if (!Array.isArray(content)) return undefined;

  const text = content
    .map((part) => {
      if (!part || typeof part !== "object") return "";
      const record = part as Record<string, unknown>;
      return record.type === "text" && typeof record.text === "string" ? record.text : "";
    })
    .join("");

  return text.length > 0 ? text : undefined;
}

export function assistantTextFromMessage(message: unknown): string | undefined {
  if (!message || typeof message !== "object") return undefined;
  const record = message as Record<string, unknown>;
  if (record.role !== "assistant") return undefined;
  return textFromContent(record.content);
}

export function userTextFromMessage(message: unknown): string | undefined {
  if (!message || typeof message !== "object") return undefined;
  const record = message as Record<string, unknown>;
  if (record.role !== "user") return undefined;
  return textFromContent(record.content);
}

export function thinkingDeltaFromEvent(event: unknown): string | undefined {
  if (!event || typeof event !== "object") return undefined;
  const streamEvent = (event as Record<string, unknown>).assistantMessageEvent;
  if (!streamEvent || typeof streamEvent !== "object") return undefined;
  const record = streamEvent as Record<string, unknown>;
  if (record.type !== "thinking_delta") return undefined;
  return typeof record.delta === "string" && record.delta.length > 0 ? record.delta : undefined;
}

export function assistantDeltaFromEvent(event: unknown): string | undefined {
  if (!event || typeof event !== "object") return undefined;
  const record = event as Record<string, unknown>;
  const streamEvent = record.assistantMessageEvent;
  if (streamEvent && typeof streamEvent === "object") {
    const streamRecord = streamEvent as Record<string, unknown>;
    if (typeof streamRecord.type === "string" && streamRecord.type !== "text_delta")
      return undefined;
    for (const key of ["text_delta", "textDelta", "delta", "text"] as const) {
      const value = streamRecord[key];
      if (typeof value === "string" && value.length > 0) return value;
    }
  }
  return undefined;
}

interface PiAgentEndEventLike {
  messages: unknown[];
}

function lastAssistantMessageFromAgentEnd(
  event: PiAgentEndEventLike,
): Record<string, unknown> | undefined {
  for (let index = event.messages.length - 1; index >= 0; index -= 1) {
    const message = event.messages[index];
    if (
      message &&
      typeof message === "object" &&
      (message as Record<string, unknown>).role === "assistant"
    ) {
      return message as Record<string, unknown>;
    }
  }
  return undefined;
}

export function agentEndWasInterrupted(event: PiAgentEndEventLike, signal?: AbortSignal): boolean {
  return (
    signal?.aborted === true || lastAssistantMessageFromAgentEnd(event)?.stopReason === "aborted"
  );
}

export interface PiTurnFailure {
  code: "length" | "missing_assistant_message" | "error";
  message: string;
}

export function failureFromAgentEnd(event: PiAgentEndEventLike): PiTurnFailure | undefined {
  const assistant = lastAssistantMessageFromAgentEnd(event);
  if (!assistant) {
    return {
      code: "missing_assistant_message",
      message: "Pi ended the turn without an assistant message",
    };
  }
  const code = assistant.stopReason;
  if (code !== "error" && code !== "length") return undefined;
  const message =
    typeof assistant.errorMessage === "string" && assistant.errorMessage.trim()
      ? assistant.errorMessage
      : code === "length"
        ? "Pi reached the model output limit"
        : "pi agent reported an error";
  return { code, message };
}

export function lastAssistantTextFromMessages(messages: unknown): string | undefined {
  if (!Array.isArray(messages)) return undefined;
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const text = assistantTextFromMessage(messages[index]);
    if (text) return text;
  }
  return undefined;
}
