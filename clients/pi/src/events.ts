import { randomUUID } from "node:crypto";
import type { PiTurnFailure } from "./pi-message.js";
import type { TurnContext } from "./context.js";
import type { SessionContext } from "./session.js";

const MAX_TURN_INPUT_CHARS = 200;
const MAX_TURN_OUTPUT_CHARS = 200;

export type InternalEventType =
  | "session.ready"
  | "session.exited"
  | "session.model_updated"
  | "session.reasoning_effort_updated"
  | "session.context_usage_updated"
  | "session.compaction_started"
  | "session.compaction_completed"
  | "session.compaction_failed"
  | "turn.started"
  | "turn.output"
  | "turn.completed"
  | "turn.failed"
  | "turn.interrupted";

export interface ContextUsagePayload {
  used_tokens: number | null;
  max_tokens: number | null;
  remaining_tokens: number | null;
  usage_ratio: number | null;
  input_tokens: number | null;
  output_tokens: number | null;
  cache_tokens: number | null;
  confidence: "exact" | "estimated" | "unknown";
}

export interface ContextUsageObservation {
  context_usage: ContextUsagePayload;
  model: string | null;
}

export type PiTopologyEntryKind =
  | "user_message"
  | "assistant_message"
  | "tool_result_message"
  | "other_message"
  | "thinking_level_change"
  | "model_change"
  | "compaction"
  | "branch_summary"
  | "custom"
  | "custom_message"
  | "label"
  | "session_info"
  | "other";

export interface PiTopologyContextEntry {
  id: string;
  kind: PiTopologyEntryKind;
}

export interface PiTopologyContext {
  entries: PiTopologyContextEntry[];
}

export interface InternalEvent {
  session_id: string;
  turn_id?: string;
  report_key: string;
  type: InternalEventType;
  data: Record<string, unknown>;
  [legacyField: string]: any;
}

const generation = randomUUID();
let sequence = 0;

export function nextReportKey(): string {
  return `${generation}:${++sequence}`;
}

function turnFact(
  context: TurnContext,
  type: InternalEventType,
  data: Record<string, unknown>,
): InternalEvent {
  return {
    session_id: context.sessionId,
    turn_id: context.turnId,
    report_key: nextReportKey(),
    type,
    data: { ...data, runtime_id: context.runtimeId },
  };
}

export function buildSessionContextUsageUpdatedEvent(
  context: TurnContext,
  usage: ContextUsagePayload,
  model?: string | null,
): InternalEvent {
  const contextUsage: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(usage)) {
    if (value !== null) contextUsage[key] = value;
  }
  const payload: Record<string, unknown> = {
    context_usage: contextUsage,
    runtime_id: context.runtimeId,
  };
  if (model !== undefined && model !== null) payload.model = model;
  return {
    session_id: context.sessionId,
    report_key: nextReportKey(),
    ...(context.turnId ? { turn_id: context.turnId } : {}),
    type: "session.context_usage_updated",
    data: payload,
  };
}

function optionalNonNegativeInteger(value: unknown): number | null | undefined {
  if (value == null) return null;
  return typeof value === "number" && Number.isInteger(value) && value >= 0 ? value : undefined;
}

function optionalRatio(value: unknown): number | null | undefined {
  if (value == null) return null;
  return typeof value === "number" && value >= 0 && value <= 1 ? value : undefined;
}

function optionalNullableString(value: unknown): string | null | undefined {
  if (value == null) return null;
  return typeof value === "string" ? value : undefined;
}

function confidence(value: unknown): ContextUsagePayload["confidence"] | undefined {
  if (value == null) return "unknown";
  return value === "exact" || value === "estimated" || value === "unknown" ? value : undefined;
}

function modelNameFromRecord(record: Record<string, unknown>): string | null | undefined {
  const direct = optionalNullableString(record.model);
  if (direct !== undefined) return direct;
  const model = record.model;
  if (!model || typeof model !== "object" || Array.isArray(model)) return null;
  const modelRecord = model as Record<string, unknown>;
  return (
    optionalNullableString(modelRecord.id) ??
    optionalNullableString(modelRecord.modelId) ??
    optionalNullableString(modelRecord.name)
  );
}

function hasObservedUsageValue(usage: ContextUsagePayload): boolean {
  return (
    usage.used_tokens !== null ||
    usage.max_tokens !== null ||
    usage.remaining_tokens !== null ||
    usage.usage_ratio !== null ||
    usage.input_tokens !== null ||
    usage.output_tokens !== null ||
    usage.cache_tokens !== null
  );
}

function contextUsageFromPontiaShape(raw: unknown): ContextUsagePayload | undefined {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return undefined;
  const record = raw as Record<string, unknown>;
  const used_tokens = optionalNonNegativeInteger(record.used_tokens);
  const max_tokens = optionalNonNegativeInteger(record.max_tokens);
  const remaining_tokens = optionalNonNegativeInteger(record.remaining_tokens);
  const usage_ratio = optionalRatio(record.usage_ratio);
  const input_tokens = optionalNonNegativeInteger(record.input_tokens);
  const output_tokens = optionalNonNegativeInteger(record.output_tokens);
  const cache_tokens = optionalNonNegativeInteger(record.cache_tokens);
  const parsedConfidence = confidence(record.confidence);

  if (
    used_tokens === undefined ||
    max_tokens === undefined ||
    remaining_tokens === undefined ||
    usage_ratio === undefined ||
    input_tokens === undefined ||
    output_tokens === undefined ||
    cache_tokens === undefined ||
    parsedConfidence === undefined
  ) {
    return undefined;
  }

  const usage = {
    used_tokens,
    max_tokens,
    remaining_tokens,
    usage_ratio,
    input_tokens,
    output_tokens,
    cache_tokens,
    confidence: parsedConfidence,
  };
  return hasObservedUsageValue(usage) ? usage : undefined;
}

function contextUsageFromPiMessage(message: unknown): ContextUsageObservation | undefined {
  if (!message || typeof message !== "object" || Array.isArray(message)) return undefined;
  const messageRecord = message as Record<string, unknown>;
  if (messageRecord.role !== "assistant") return undefined;
  const usage = messageRecord.usage;
  if (!usage || typeof usage !== "object" || Array.isArray(usage)) return undefined;
  const usageRecord = usage as Record<string, unknown>;
  const input_tokens = optionalNonNegativeInteger(usageRecord.input);
  const output_tokens = optionalNonNegativeInteger(usageRecord.output);
  const cache_read_tokens = optionalNonNegativeInteger(usageRecord.cacheRead);
  const cache_write_tokens = optionalNonNegativeInteger(usageRecord.cacheWrite);
  const used_tokens = optionalNonNegativeInteger(usageRecord.totalTokens);
  const model = modelNameFromRecord(messageRecord);

  if (
    input_tokens === undefined ||
    output_tokens === undefined ||
    cache_read_tokens === undefined ||
    cache_write_tokens === undefined ||
    used_tokens === undefined ||
    model === undefined
  ) {
    return undefined;
  }

  const context_usage: ContextUsagePayload = {
    used_tokens,
    max_tokens: null,
    remaining_tokens: null,
    usage_ratio: null,
    input_tokens,
    output_tokens,
    cache_tokens:
      cache_read_tokens === null && cache_write_tokens === null
        ? null
        : (cache_read_tokens ?? 0) + (cache_write_tokens ?? 0),
    confidence: "estimated",
  };
  return hasObservedUsageValue(context_usage) ? { context_usage, model } : undefined;
}

export function contextUsageFromPiContext(ctx: unknown): ContextUsageObservation | undefined {
  if (!ctx || typeof ctx !== "object" || Array.isArray(ctx)) return undefined;
  const record = ctx as Record<string, unknown>;
  const getContextUsage = record.getContextUsage;
  if (typeof getContextUsage !== "function") return undefined;

  let rawUsage: unknown;
  try {
    rawUsage = getContextUsage.call(ctx);
  } catch {
    return undefined;
  }
  if (!rawUsage || typeof rawUsage !== "object" || Array.isArray(rawUsage)) return undefined;
  const usage = rawUsage as Record<string, unknown>;
  const used_tokens = optionalNonNegativeInteger(usage.tokens);
  const max_tokens = optionalNonNegativeInteger(usage.contextWindow);
  const percent =
    usage.percent == null
      ? null
      : typeof usage.percent === "number" && usage.percent >= 0 && usage.percent <= 100
        ? usage.percent
        : undefined;
  const model = modelNameFromRecord(record);

  if (
    used_tokens === undefined ||
    max_tokens === undefined ||
    percent === undefined ||
    model === undefined
  ) {
    return undefined;
  }

  const context_usage: ContextUsagePayload = {
    used_tokens,
    max_tokens,
    remaining_tokens:
      used_tokens !== null && max_tokens !== null ? Math.max(0, max_tokens - used_tokens) : null,
    usage_ratio: percent === null ? null : percent / 100,
    input_tokens: null,
    output_tokens: null,
    cache_tokens: null,
    confidence: "estimated",
  };
  return hasObservedUsageValue(context_usage) ? { context_usage, model } : undefined;
}

export function contextUsageFromPiEvent(event: unknown): ContextUsageObservation | undefined {
  if (!event || typeof event !== "object" || Array.isArray(event)) return undefined;
  const record = event as Record<string, unknown>;
  const context_usage = contextUsageFromPontiaShape(record.context_usage);
  if (context_usage) return { context_usage, model: modelNameFromRecord(record) ?? null };
  return contextUsageFromPiMessage(record.message);
}

function mergeContextUsageObservations(
  primary: ContextUsageObservation | undefined,
  secondary: ContextUsageObservation | undefined,
): ContextUsageObservation | undefined {
  if (!primary) return secondary;
  if (!secondary) return primary;
  const context_usage: ContextUsagePayload = {
    used_tokens: secondary.context_usage.used_tokens ?? primary.context_usage.used_tokens,
    max_tokens: secondary.context_usage.max_tokens ?? primary.context_usage.max_tokens,
    remaining_tokens:
      secondary.context_usage.remaining_tokens ?? primary.context_usage.remaining_tokens,
    usage_ratio: secondary.context_usage.usage_ratio ?? primary.context_usage.usage_ratio,
    input_tokens: primary.context_usage.input_tokens ?? secondary.context_usage.input_tokens,
    output_tokens: primary.context_usage.output_tokens ?? secondary.context_usage.output_tokens,
    cache_tokens: primary.context_usage.cache_tokens ?? secondary.context_usage.cache_tokens,
    confidence:
      primary.context_usage.confidence === "exact" || secondary.context_usage.confidence === "exact"
        ? "exact"
        : primary.context_usage.confidence === "estimated" ||
            secondary.context_usage.confidence === "estimated"
          ? "estimated"
          : "unknown",
  };
  return hasObservedUsageValue(context_usage)
    ? { context_usage, model: primary.model ?? secondary.model }
    : undefined;
}

export function contextUsageFromPiHook(
  event: unknown,
  ctx?: unknown,
): ContextUsageObservation | undefined {
  return mergeContextUsageObservations(
    contextUsageFromPiEvent(event),
    contextUsageFromPiContext(ctx),
  );
}

export function buildTurnStartedEvent(
  context: TurnContext,
  reportKey: string,
  previousLeafId: string | null = null,
  topologyContext?: PiTopologyContext,
): InternalEvent {
  const data: Record<string, unknown> = {
    runtime_id: context.runtimeId,
    input_summary:
      context.input === undefined
        ? undefined
        : Array.from(context.input).slice(0, MAX_TURN_INPUT_CHARS).join(""),
    previous_leaf_id: previousLeafId,
  };
  if (context.inboxMessageId) data.inbox_message_id = context.inboxMessageId;
  if (topologyContext) data.topology_context = topologyContext;
  return {
    session_id: context.sessionId,
    report_key: reportKey,
    type: "turn.started",
    data,
  };
}

export function buildTurnOutputEvent(context: TurnContext, output: string): InternalEvent {
  return turnFact(context, "turn.output", {
    output_summary: Array.from(output).slice(0, MAX_TURN_OUTPUT_CHARS).join(""),
  });
}

export function buildTurnCompletedEvent(
  context: TurnContext,
  terminalLeafId: string | null = null,
): InternalEvent {
  return turnFact(context, "turn.completed", {
    terminal_leaf_id: terminalLeafId,
  });
}

export function buildTurnFailedEvent(
  context: TurnContext,
  failure: PiTurnFailure,
  terminalLeafId: string | null = null,
): InternalEvent {
  return turnFact(context, "turn.failed", {
    failure_message: failure.message,
    failure_code: failure.code,
    terminal_leaf_id: terminalLeafId,
  });
}

export function buildTurnInterruptedEvent(
  context: TurnContext,
  terminalLeafId: string | null = null,
): InternalEvent {
  return turnFact(context, "turn.interrupted", {
    terminal_leaf_id: terminalLeafId,
  });
}

export function buildSessionReadyEvent(context: SessionContext): InternalEvent {
  const payload: Record<string, unknown> = {
    runtime_id: context.runtimeId,
  };
  if (context.clientSessionKey) payload.client_session_key = context.clientSessionKey;
  if (context.clientSessionFile) payload.client_session_file = context.clientSessionFile;
  if (context.clientSessionDir) payload.client_session_dir = context.clientSessionDir;
  if (context.clientCwd) payload.client_cwd = context.clientCwd;

  return {
    session_id: context.sessionId,
    report_key: nextReportKey(),
    type: "session.ready",
    data: payload,
  };
}

export function buildSessionExitedEvent(context: SessionContext, reason: string): InternalEvent {
  return {
    session_id: context.sessionId,
    report_key: nextReportKey(),
    type: "session.exited",
    data: {
      reason,
      runtime_id: context.runtimeId,
    },
  };
}
