export interface Team {
  id: string;
  name: string;
  slug: string;
  role: "owner" | "member";
  member_count: number;
  pending_inbox_count: number;
  last_channel_id: string;
}
export interface Members {
  members: { user_id: string; display_name: string | null; role: string }[];
  bots: { id: string; name: string; owner_user_id: string }[];
}
export interface RequestCard {
  request_id: string;
  target_team_bot_id: string;
  latest_message_version: number;
  status: "pending" | "delivered" | "returned" | "dismissed";
  close_reason: string | null;
  source_message_id: string;
}
export interface InboxItem {
  request_id: string;
  team_id: string;
  owner_user_id: string;
  target_device_id: string;
}
export interface ChannelMessage {
  id: string;
  seq: number;
  body: string;
  sender_user_id: string;
  sender_team_bot_id: string | null;
  source_request_id: string | null;
  created_at: string;
  mentions: { target_kind: "team_bot"; target_id: string }[];
  requests: RequestCard[];
}
