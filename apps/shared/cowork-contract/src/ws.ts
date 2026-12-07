import type { PresencePreference } from "./enums";
type ChannelMessageEventType =
  | "message.created"
  | "message.updated"
  | "message.deleted"
  | "channel.created"
  | "channel.updated"
  | "channel.archived";
type EventType =
  | "request.updated"
  | "inbox.updated"
  | "attention.updated"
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
  | {
      [T in ChannelMessageEventType]: {
        type: T;
        sync_seq?: number;
        parent_channel_id?: string | null;
        parent_message_id?: string | null;
        [field: string]: unknown;
      };
    }[ChannelMessageEventType]
  | { [T in EventType]: { type: T; sync_seq?: number; [field: string]: unknown } }[EventType]
  | {
      type: "session.ready";
      sync_seq: number;
      online_user_ids: string[];
      preference: PresencePreference;
    }
  | { type: "presence.updated"; online_user_ids: string[] }
  | { type: "self.presence_updated"; preference: PresencePreference };
export type WsClientFrame = { type: "ping" };
export const WS_SESSION_EXPIRED = 4001;
export const WS_MEMBERSHIP_REVOKED = 4003;
