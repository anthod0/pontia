import type { SDKMessage, SDKResultMessage, TerminalReason } from "@anthropic-ai/claude-agent-sdk";

export type InteractionOption = { key: string; label: string; intent: "positive" | "negative" };

export type HostEvent =
  | { kind: "compaction"; phase: "started" | "completed" | "failed"; data: Record<string, unknown> }
  | { kind: "ready"; native_session_id: string }
  | { kind: "model"; model: string }
  | { kind: "reasoning_effort"; reasoning_effort: string | null }
  | {
      kind: "context_usage";
      context_usage: {
        used_tokens: number;
        max_tokens: number;
        remaining_tokens: number;
        usage_ratio: number;
      } & (
        | { confidence: "estimated" }
        | { confidence: "exact"; input_tokens: number; output_tokens: number; cache_tokens: number }
      );
    }
  | { kind: "started"; input_id: string }
  | { kind: "text"; input_id: string; item_id: string; delta: string }
  | { kind: "reasoning"; input_id: string; item_id: string; delta: string }
  | { kind: "input"; input_id: string; item_id: string; text: string }
  | { kind: "tool"; input_id: string; call_id: string; name: string; arguments: unknown }
  | { kind: "tool_progress"; input_id: string; call_id: string }
  | { kind: "tool_result"; input_id: string; call_id: string; failed: boolean; content: unknown }
  | ({
      kind: "finished";
      input_id: string;
      result_id: string;
      history_anchor: string;
    } & (
      | { outcome: "failed"; failure: TurnFailure }
      | { outcome: "completed" | "interrupted"; failure?: never }
    ))
  | { kind: "unavailable"; reason: string; result?: ResultDiagnostic }
  | { kind: "retry"; reason: "authentication_failed_retrying" | "api_request_retrying" | null }
  | {
      kind: "interaction_requested";
      interaction_key: string;
      title: string;
      description: string;
      options: InteractionOption[];
      blocking: boolean;
      allows_custom_text: boolean;
      authorization_digest: string;
    }
  | {
      kind: "interaction_settled";
      interaction_key: string;
      authorization_digest: string;
      outcome: "resolved" | "expired";
    }
  | { kind: "closed"; history_anchor?: string };

function reportKey(host: string, sequence: number, event: HostEvent): string | undefined {
  switch (event.kind) {
    case "interaction_requested":
      return `claude:${host}:${event.interaction_key}`;
    case "interaction_settled":
      return `claude:${host}:${event.interaction_key}:settled`;
    case "started":
      return `claude:${host}:${event.input_id}:start`;
    case "finished":
      return `claude:${host}:${event.result_id}`;
    case "model":
    case "reasoning_effort":
    case "context_usage":
    case "compaction":
    case "ready":
      return `claude:${host}:${sequence}`;
  }
}

export function hostObservation(host: string, sequence: number, event: HostEvent) {
  return {
    host_id: host,
    sequence,
    report_key: reportKey(host, sequence, event),
    ...(event.kind === "interaction_settled"
      ? { registration_key: `claude:${host}:${event.interaction_key}` }
      : {}),
    event,
  };
}

export type Emit = (event: HostEvent) => void;
export type ResultDiagnostic = Pick<
  SDKResultMessage,
  "subtype" | "is_error" | "stop_reason" | "terminal_reason"
>;
export class FactError extends Error {
  readonly result: ResultDiagnostic;
  constructor(reason: string, message: SDKResultMessage) {
    super(reason);
    this.result = {
      subtype: message.subtype,
      is_error: message.is_error,
      stop_reason: message.stop_reason,
      terminal_reason: message.terminal_reason,
    };
  }
}

type Outcome = "completed" | "failed" | "interrupted";

type TurnFailure = {
  summary: string;
  detail: string;
  code: string;
  category: "auth" | "quota" | "model" | "network" | "unknown" | "protocol";
  retryable: boolean;
};

function failureCategory(code: string): TurnFailure["category"] {
  switch (code) {
    case "authentication_failed":
    case "verification_required":
    case "oauth_org_not_allowed":
    case "cloud_credential_error":
      return "auth";
    case "billing_error":
    case "rate_limit":
    case "account_on_hold":
    case "budget_exhausted":
    case "blocking_limit":
    case "rapid_refill_breaker":
    case "error_max_budget_usd":
      return "quota";
    case "max_tokens":
    case "max_output_tokens":
    case "prompt_too_long":
    case "model_error":
    case "model_not_found":
    case "invalid_request":
    case "refusal":
    case "image_error":
      return "model";
    case "overloaded":
    case "server_error":
      return "network";
    case "result_without_start":
    case "unsupported_result":
      return "protocol";
    default:
      return "unknown";
  }
}

function boundedText(text: string, bytes: number): string {
  return new TextDecoder().decode(Buffer.from(text).subarray(0, bytes), { stream: true });
}

function resultFailure(
  message: SDKResultMessage,
  assistant: { code: string; text: string } | undefined,
  anomaly?: string,
): TurnFailure {
  const { subtype, terminal_reason, stop_reason, is_error } = message;
  const errors = "errors" in message ? message.errors : undefined;
  const result = "result" in message ? message.result : undefined;
  const code =
    assistant?.code ??
    anomaly ??
    (["max_tokens", "refusal"].includes(stop_reason ?? "")
      ? stop_reason!
      : (terminal_reason ?? subtype));
  const cause =
    errors?.find((text) => text.trim()) ||
    result?.trim() ||
    assistant?.text.trim() ||
    `Claude execution failed (${code})`;
  const category = failureCategory(code);
  return {
    category,
    summary: boundedText(cause.trim().split("\n", 1)[0]!, 512),
    detail: boundedText(
      JSON.stringify({
        subtype,
        is_error,
        terminal_reason,
        stop_reason,
        anomaly,
        assistant,
        errors,
        result,
      }),
      8192,
    ),
    code,
    retryable: category === "network" || code === "rate_limit",
  };
}

const terminalOutcomes = {
  blocking_limit: "failed",
  rapid_refill_breaker: "failed",
  prompt_too_long: "failed",
  image_error: "failed",
  model_error: "failed",
  api_error: "failed",
  malformed_tool_use_exhausted: "failed",
  aborted_streaming: "interrupted",
  aborted_tools: "interrupted",
  stop_hook_prevented: "failed",
  hook_stopped: "failed",
  tool_deferred: "failed",
  max_turns: "failed",
  background_requested: "failed",
  completed: "completed",
  budget_exhausted: "failed",
  structured_output_retry_exhausted: "failed",
  tool_deferred_unavailable: "failed",
  turn_setup_failed: "failed",
} satisfies Record<TerminalReason, Outcome>;

function outcome(message: SDKResultMessage): Outcome | undefined {
  if (message.stop_reason === "max_tokens" || message.stop_reason === "refusal") return "failed";
  if (message.terminal_reason !== undefined) {
    if (!Object.hasOwn(terminalOutcomes, message.terminal_reason)) return undefined;
    return terminalOutcomes[message.terminal_reason as TerminalReason];
  }
  return message.subtype === "success" && !message.is_error ? "completed" : "failed";
}

function association(
  message: Pick<SDKResultMessage, "user_message_uuid" | "user_message_uuids">,
  inputs: Set<string>,
): "none" | "matched" | "conflict" {
  const ids =
    message.user_message_uuids ?? (message.user_message_uuid ? [message.user_message_uuid] : []);
  if (!ids.length) return message.user_message_uuid ? "conflict" : "none";
  return ids.every((id) => inputs.has(id)) &&
    (!message.user_message_uuid || ids.includes(message.user_message_uuid))
    ? "matched"
    : "conflict";
}

// One Pontia task, including native steering continuations.
export class InputFacts {
  started = false;
  finished = false;
  private assistantError?: { code: string; text: string };
  private inputs: Set<string>;
  private pending: Set<string>;
  // Steering text until a native frame proves which reply consumed it.
  private unconsumed = new Map<string, string>();
  private ownsReplies = false;
  private streamMessage?: string;
  private streamedText = new Set<string>();
  private streamedReasoning = new Set<string>();
  private complete = new Set<string>();
  private tools = new Set<string>();
  private progressingTools = new Set<string>();
  historyAnchor: string;

  constructor(
    readonly id: string,
    private emit: Emit,
  ) {
    this.historyAnchor = id;
    this.inputs = new Set([id]);
    this.pending = new Set([id]);
  }

  steer(id: string, text: string): void {
    this.inputs.add(id);
    this.pending.add(id);
    this.unconsumed.set(id, text);
  }

  private consumed(message: Pick<SDKResultMessage, "user_message_uuid" | "user_message_uuids">) {
    const ids =
      message.user_message_uuids ?? (message.user_message_uuid ? [message.user_message_uuid] : []);
    for (const id of ids) {
      const text = this.unconsumed.get(id);
      if (text === undefined) continue;
      this.unconsumed.delete(id);
      this.emit({ kind: "input", input_id: this.id, item_id: id, text });
    }
  }

  accept(message: SDKMessage): void {
    if ("parent_tool_use_id" in message && message.parent_tool_use_id) return;
    if (
      message.type === "tool_progress" &&
      !this.finished &&
      this.tools.has(message.tool_use_id) &&
      !this.progressingTools.has(message.tool_use_id)
    ) {
      this.progressingTools.add(message.tool_use_id);
      this.emit({ kind: "tool_progress", input_id: this.id, call_id: message.tool_use_id });
      return;
    }
    if (message.type === "result") {
      const match = association(message, this.inputs);
      if (match === "none") return; // An automatic/background result does not consume our task.
      this.ownsReplies = false;
      this.streamMessage = undefined;
      if (match === "conflict") {
        throw new FactError("input_association_conflict", message);
      }
      if (this.finished) return;
      const terminal = outcome(message);
      const anomaly = !this.started
        ? "result_without_start"
        : !terminal
          ? "unsupported_result"
          : undefined;
      this.start();
      this.consumed(message);

      const ids = message.user_message_uuids ?? [message.user_message_uuid!];
      for (const id of ids) this.pending.delete(id);
      // A native result may finish only the round displaced by steering.
      if (this.pending.size && !anomaly) {
        this.assistantError = undefined;
        return;
      }
      const finalOutcome =
        anomaly || (terminal === "completed" && (this.assistantError || message.is_error))
          ? "failed"
          : (terminal ?? "failed");
      this.finished = true;
      this.emit({
        kind: "finished",
        input_id: this.id,
        result_id: message.uuid,
        history_anchor: this.historyAnchor,
        ...(finalOutcome === "failed"
          ? { outcome: finalOutcome, failure: resultFailure(message, this.assistantError, anomaly) }
          : { outcome: finalOutcome }),
      });
      if (anomaly) throw new FactError(anomaly, message);
      return;
    }
    if (this.finished) return;
    if (message.type === "stream_event" || message.type === "assistant") {
      const match = association(message, this.inputs);
      if (match === "conflict") throw new Error("input_association_conflict");
      if (match === "matched") {
        this.ownsReplies = true;
        this.start();
        this.consumed(message);
      }
      if (!this.ownsReplies) return;
      if (message.type === "stream_event") {
        const event = message.event;
        if (event.type === "message_start") this.streamMessage = event.message.id;
        if (this.streamMessage) {
          if (event.type === "content_block_start" && event.content_block.type === "text") {
            this.streamedText.add(this.streamMessage);
            this.text(`${this.streamMessage}:${event.index}`, event.content_block.text);
          }
          if (event.type === "content_block_start" && event.content_block.type === "thinking") {
            this.streamedReasoning.add(this.streamMessage);
            this.reasoning(`${this.streamMessage}:${event.index}`, event.content_block.thinking);
          }
          if (event.type === "content_block_delta" && event.delta.type === "text_delta") {
            this.streamedText.add(this.streamMessage);
            this.text(`${this.streamMessage}:${event.index}`, event.delta.text);
          }
          if (event.type === "content_block_delta" && event.delta.type === "thinking_delta") {
            this.streamedReasoning.add(this.streamMessage);
            this.reasoning(`${this.streamMessage}:${event.index}`, event.delta.thinking);
          }
        }
        if (event.type === "message_stop") this.streamMessage = undefined;
      } else {
        this.historyAnchor = message.uuid;
        const reply = message.message;
        this.assistantError = message.error
          ? {
              code: message.error,
              text: reply.content
                .flatMap((block) => (block.type === "text" ? [block.text] : []))
                .join("\n"),
            }
          : undefined;
        // The SDK emits distinct block envelopes sharing the API message ID.
        if (this.complete.has(message.uuid)) return;
        this.complete.add(message.uuid);
        for (const [index, block] of reply.content.entries()) {
          if (block.type === "thinking" && !this.streamedReasoning.has(reply.id))
            this.reasoning(`${message.uuid}:${index}`, block.thinking);
          if (block.type === "text" && !this.streamedText.has(reply.id))
            this.text(`${message.uuid}:${index}`, block.text);
          if (block.type === "tool_use" && !this.tools.has(block.id)) {
            this.tools.add(block.id);
            this.emit({
              kind: "tool",
              input_id: this.id,
              call_id: block.id,
              name: block.name,
              arguments: block.input,
            });
          }
        }
      }
    }
    if (message.type === "user" && Array.isArray(message.message.content)) {
      for (const block of message.message.content) {
        if (block.type === "tool_result" && this.tools.delete(block.tool_use_id)) {
          this.progressingTools.delete(block.tool_use_id);
          if (message.uuid) this.historyAnchor = message.uuid;
          this.emit({
            kind: "tool_result",
            input_id: this.id,
            call_id: block.tool_use_id,
            failed: block.is_error === true,
            content: block.content ?? null,
          });
        }
      }
    }
  }

  private start(): void {
    if (this.started) return;
    this.started = true;
    this.emit({ kind: "started", input_id: this.id });
  }

  private text(item_id: string, delta: string): void {
    if (delta) this.emit({ kind: "text", input_id: this.id, item_id, delta });
  }

  private reasoning(item_id: string, delta: string): void {
    if (delta) this.emit({ kind: "reasoning", input_id: this.id, item_id, delta });
  }
}
