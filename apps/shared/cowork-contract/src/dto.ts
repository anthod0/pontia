import type {
  TeamRole,
  BotWorkStatus,
  RequestStatus,
  MentionKind,
  AttentionKind,
  PresencePreference,
  ChannelKind,
  BotAvatarColor,
  BotAvatarShape,
} from "./enums";
export interface Team {
  allow_permanent_invites: boolean;
  id: string;
  name: string;
  slug: string;
  role: TeamRole;
  member_count: number;
  pending_inbox_count: number;
  last_channel_id: string;
  description?: string | null;
  avatar_url?: string | null;
  unread_attention_count?: number;
  in_progress_inbox_count?: number;
  completed_inbox_count?: number;
  onboarding_dismissed_at?: string | null;
}
export interface ChannelSummary {
  id: string;
  kind: ChannelKind;
  slug: string | null;
  name: string;
  topic: string | null;
  is_default: number;
  created_at: string;
  last_message_seq: number;
  last_read_seq: number;
  unread_count: number;
  unread_mention_count: number;
  peer_user_id: string | null;
}
export interface TeamMember {
  user_id: string;
  display_name: string | null;
  avatar_url?: string | null;
  role: Team["role"];
}
export interface PublicTeamBot {
  id: string;
  name: string;
  owner_user_id: string;
  device_id?: string;
  local_bot_id?: string;
  work_status: BotWorkStatus;
  avatar_shape: BotAvatarShape | null;
  avatar_color: BotAvatarColor | null;
}
export interface DefaultBot {
  bot: (PublicTeamBot & { device_id: string; local_bot_id: string }) | null;
  pending_proxy_count: number;
}
export interface TeamInvite {
  id: string;
  code: string;
  label: string | null;
  max_uses: number | null;
  use_count: number;
  expires_at: string | null;
  revoked_at: string | null;
  created_at: string;
}
export interface Members {
  members: TeamMember[];
  bots: PublicTeamBot[];
}
type Flag = boolean | 0 | 1;
export interface RequestCard<Target extends string | null = string> {
  request_id: string;
  target_team_bot_id: Target;
  latest_message_version: number;
  status: RequestStatus;
  mention_kind?: MentionKind;
  target_user_id?: string | null;
  is_self_trigger?: Flag;
  rejection_reason?: string | null;
  close_reason: string | null;
  source_message_id: string;
}
export interface SelfTriggerRequest {
  request_id: string;
  target_device_id: string;
  target_local_bot_id: string;
  target_team_bot_id: string;
  latest_message_version: number;
}
export interface AttachmentSummary {
  id: string;
  filename: string;
  content_type: string;
  size_bytes: number;
}
export interface MessageAttachment extends AttachmentSummary {
  width: number | null;
  height: number | null;
  sha256: string;
}
export interface InboxItem extends SelfTriggerRequest {
  attachments_json?: string;
  team_id: string;
  owner_user_id: string;
  channel_id: string;
  channel_name: string;
  source_message_id: string;
  sender_user_id: string;
  sender_display_name: string;
  sender_role: Team["role"];
  target_bot_name: string;
  snapshot_body: string;
  latest_body: string;
  source_edited: Flag;
  is_self_trigger: Flag;
  status: RequestCard["status"];
  mention_kind?: MentionKind;
  local_bot_message_id?: string | null;
  created_at: string;
}
export interface ChannelMessage<Target extends string | null = string> {
  id: string;
  seq: number;
  body: string;
  sender_user_id: string;
  sender_team_bot_id: string | null;
  source_request_id: string | null;
  created_at: string;
  kind?: "user" | "bot_return" | "system";
  mention_kind?: MentionKind;
  edit_version?: number;
  edited_at?: string | null;
  deleted_at?: string | null;
  reply_to?: string | null;
  topic?: TopicSummary | null;
  system_event?: { type: "topic_created"; topic_id: string } | null;
  mentions: { target_kind: MentionKind; target_id: string }[];
  attachments?: MessageAttachment[];
  requests: RequestCard<Target>[];
}

export type TopicPreviewMessage = Pick<
  ChannelMessage,
  "id" | "body" | "sender_user_id" | "sender_team_bot_id" | "created_at"
>;
export type TopicStatus = "open" | "closed";
export interface TopicSummary {
  archived_at: string | null;
  id: string;
  parent_channel_id: string;
  parent_message_id: string | null;
  opening_message_id: string;
  name: string;
  created_by: string;
  created_at: string;
  last_message_at: string;
  latest_reply?: TopicPreviewMessage | null;
}
export interface TopicListItem extends TopicSummary {
  opening_preview: string | null;
}
export interface TopicDetail {
  topic: TopicSummary;
  opening_message: ChannelMessage<string | null>;
  parent_channel: ChannelSummary & { archived_at: string | null };
}

export interface AttentionItem {
  id: string;
  user_id: string;
  team_id: string;
  channel_id: string;
  channel_name: string;
  attention_kind: AttentionKind;
  message_id: string;
  message_seq: number;
  actor_user_id: string;
  actor_display_name: string;
  preview_text: string;
  unread_count: number;
  sync_seq: number;
  created_at: string;
  updated_at: string;
}
export interface InboxSummary {
  teams: Team[];
  pending_items: InboxItem[];
  in_progress_items: InboxItem[];
  attention_items: AttentionItem[];
  completed_count: number;
  total_pending_count: number;
  total_unread_attention_count: number;
}
export type MessagePage = {
  messages: ChannelMessage<string | null>[];
  request_updates: RequestCard<string | null>[];
  sync_seq: number;
};
export type TopicPage = { topics: TopicListItem[]; next_cursor: string | null };
export interface TeamSnapshot extends Members {
  initial_feed?: ({ channel_id: string } & (MessagePage | TopicPage)) | null;
  team: Team;
  channels: ChannelSummary[];
  recent_topics: TopicSummary[];
  online_user_ids: string[];
  my_presence_preference: PresencePreference;
  my_default_bot: DefaultBot;
  sync_seq: number;
  active_requests: RequestCard<string | null>[];
}
