import type { PresencePreference } from "./enums";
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
  | "bot.updated"
  | "bot.added"
  | "bot.removed"
  | "bot.status_changed"
  | "team.updated";
export type WsServerEvent =
  | { [T in EventType]: { type: T; [field: string]: unknown } }[EventType]
  | { type: "presence.updated"; online_user_ids: string[] }
  | { type: "self.presence_updated"; preference: PresencePreference };
export type WsClientFrame = { type: "ping" };
export const WS_SESSION_EXPIRED = 4001;
export const WS_MEMBERSHIP_REVOKED = 4003;
