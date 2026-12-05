import type { TeamDurableObject } from "./do/team";

export interface Env {
  DB: D1Database;
  COWORK_FILES: R2Bucket;
  PUBLIC_FILES: R2Bucket;
  PUBLIC_FILES_ORIGIN: string;
  TEAM_DO: DurableObjectNamespace<TeamDurableObject>;
  JWT_SECRET: string;
  PUBLIC_DASHBOARD_ORIGIN: string;
  FILE_INIT_RATE_LIMIT: RateLimit;
  COWORK_RATE_LIMIT: RateLimit;
}
export interface Actor {
  userId: string;
  displayName: string | null;
  avatarUrl: string | null;
}
export interface ReturnInput {
  userId: string;
  requestId: string;
  body: string;
  attachmentIds?: string[];
}
export const errors = {
  file_too_large: 413,
  storage_quota_exceeded: 413,
  too_many_attachments: 400,
  file_not_ready: 409,
  hash_mismatch: 400,
  unsupported_image: 415,
  invalid_input: 400,
  invite_expiry_required: 400,
  invite_expiry_exceeds_seven_days: 400,
  unauthorized: 401,
  forbidden: 403,
  team_limit_reached: 403,
  member_removed: 403,
  not_found: 404,
  channel_archived: 410,
  team_archived: 410,
  team_full: 409,
  conflict: 409,
  invalid_invite: 410,
  request_expired: 410,
  version_conflict: 409,
  delivery_in_progress: 409,
  invalid_state: 409,
  rate_limited: 429,
} as const;
export function fail(code: keyof typeof errors): never {
  throw new Error(code);
}
export function domainError(error: unknown) {
  if (error instanceof Error && Object.hasOwn(errors, error.message)) {
    const code = error.message as keyof typeof errors;
    return { error: code, status: errors[code] };
  }
  return null;
}

export type TeamRole = "owner" | "member";
export type BotWorkStatus = "offline" | "idle" | "processing";
export type DeviceBot = { userId: string; deviceId: string; localBotId: string };
export type BotMetadata = {
  displayName?: string;
  description?: string | null;
  avatarShape?: string;
  avatarColor?: string;
};
export type DeviceBotChange =
  | { kind: "status"; workStatus: BotWorkStatus }
  | { kind: "metadata"; metadata: BotMetadata }
  | { kind: "delete" };
export interface DeviceUnbindInput {
  deviceId: string;
  userId: string;
  targets: { teamId: string; doObjectId: string }[];
}

type EventType =
  | "message.created"
  | "message.updated"
  | "message.deleted"
  | "request.updated"
  | "inbox.updated"
  | "attention.updated"
  | "channel.created"
  | "channel.updated"
  | "channel.archived"
  | "member.joined"
  | "member.updated"
  | "member.left"
  | "member.removed"
  | "owner.transferred"
  | "bot.added"
  | "bot.updated"
  | "bot.removed"
  | "bot.status_changed"
  | "presence.updated"
  | "self.presence_updated"
  | "team.updated";
export type WsServerEvent = { [T in EventType]: { type: T; [field: string]: unknown } }[EventType];
export type WsClientFrame = { type: "ping" };
