export const TEAM_ROLES = ["owner", "member"] as const;
export type TeamRole = (typeof TEAM_ROLES)[number];
export const BOT_WORK_STATUSES = ["offline", "idle", "processing"] as const;
export type BotWorkStatus = (typeof BOT_WORK_STATUSES)[number];
export const REQUEST_STATUSES = ["pending", "delivered", "returned", "dismissed"] as const;
export type RequestStatus = (typeof REQUEST_STATUSES)[number];
export const MENTION_KINDS = ["team_bot", "user"] as const;
export type MentionKind = (typeof MENTION_KINDS)[number];
export const ATTENTION_KINDS = ["mention", "dm"] as const;
export type AttentionKind = (typeof ATTENTION_KINDS)[number];
export const PRESENCE_PREFERENCES = ["online", "invisible"] as const;
export type PresencePreference = (typeof PRESENCE_PREFERENCES)[number];
export const CHANNEL_KINDS = ["channel", "dm", "forum", "topic"] as const;
export type ChannelKind = (typeof CHANNEL_KINDS)[number];
export const BOT_AVATAR_COLORS = [
  "blue",
  "aqua",
  "green",
  "yellow",
  "orange",
  "purple",
  "indigo",
  "brown",
  "rose",
] as const;
export type BotAvatarColor = (typeof BOT_AVATAR_COLORS)[number];
export const BOT_AVATAR_SHAPES = [
  "classic",
  "mochi",
  "cloud",
  "drop",
  "blob",
  "ghost",
  "onigiri",
  "egg",
  "pudding",
] as const;
export type BotAvatarShape = (typeof BOT_AVATAR_SHAPES)[number];

export function isBotWorkStatus(value: unknown): value is BotWorkStatus {
  return BOT_WORK_STATUSES.some((status) => value === status);
}
