import type { Bot } from "../../api/types";
import type {
  AttachmentSummary,
  ChannelMessage,
  ChannelSummary,
  CoworkRequest,
  DefaultBot,
  InboxItem,
  InboxSummary,
  Members,
  MessageAttachment,
  PresencePreference,
  RequestCard,
  SelfTriggerRequest,
  Team,
  TopicDetail,
  TopicSummary,
  TopicStatus,
  TeamInvite,
  TeamSnapshot,
} from "./types";

export type MessageInput = {
  body: string;
  mentions: ChannelMessage["mentions"];
  attachment_ids?: string[];
};
export type BotChoice = Pick<Bot, "name" | "avatar_shape" | "avatar_color"> & {
  device_id: string;
  local_bot_id: string;
};
type Profile = Pick<Team, "name" | "description" | "avatar_url">;
type Invite = { id: string; code: string };
export type InvitePreview = Pick<Team, "name" | "avatar_url" | "member_count"> & {
  inviter: string;
  status: string;
  already_member: boolean;
  team_id: string;
};
type Target = { target_team_bot_id: string; expected_message_version: number };
type MessagePage = {
  messages: ChannelMessage<string | null>[];
  request_updates: RequestCard<string | null>[];
  sync_seq: number;
};
export type MessageQuery =
  | { cursor: number; limit?: number }
  | { after_seq: number; after_sync_seq: number };
export type SummaryFilters = { current_device_id?: string; current_bot_id?: string };
const team = (id: string) => "/teams/" + encodeURIComponent(id);
const channel = (id: string, cid: string) => team(id) + "/channels/" + encodeURIComponent(cid);
const invite = (code: string) => "/invites/" + encodeURIComponent(code);
export const filePath = (id: string, fid: string) => team(id) + "/files/" + encodeURIComponent(fid);
const channelFilesPath = (id: string, cid: string) => channel(id, cid) + "/files";
function query(values?: MessageQuery | SummaryFilters | { cursor?: string; status: TopicStatus }) {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(values ?? {}))
    if (value !== undefined) params.set(key, String(value));
  return params.size ? "?" + params : "";
}

export class CoworkApi {
  constructor(private readonly request: CoworkRequest) {}
  createTeam(name: string) {
    return this.request<Pick<Team, "id" | "name" | "slug"> & { channel_id: string }>("/teams", {
      name,
    });
  }
  snapshot(id: string, cid?: string, signal?: AbortSignal) {
    return this.request<TeamSnapshot>(
      team(id) + "/snapshot" + (cid ? "?channel_id=" + encodeURIComponent(cid) : ""),
      undefined,
      { signal },
    );
  }
  channels(id: string, signal: AbortSignal) {
    return this.request<Pick<TeamSnapshot, "channels" | "recent_topics">>(
      team(id) + "/channels",
      undefined,
      {
        signal,
      },
    );
  }
  createChannel(id: string, name: string, kind: "channel" | "forum" = "channel") {
    return this.request<ChannelSummary>(team(id) + "/channels", { name, kind });
  }
  topics(
    id: string,
    cid: string,
    signal: AbortSignal,
    cursor?: string,
    status: TopicStatus = "open",
  ) {
    return this.request<{ topics: TopicSummary[]; next_cursor: string | null }>(
      channel(id, cid) + "/topics" + query({ cursor, status }),
      undefined,
      { signal },
    );
  }
  topic(id: string, tid: string, signal: AbortSignal) {
    return this.request<TopicDetail>(team(id) + "/topics/" + encodeURIComponent(tid), undefined, {
      signal,
    });
  }
  createTopic(
    id: string,
    cid: string,
    input: { name: string } & (MessageInput | { parent_message_id: string }),
  ) {
    return this.request<TopicDetail & { self_trigger_requests?: SelfTriggerRequest[] }>(
      channel(id, cid) + "/topics",
      input,
    );
  }
  editChannel(id: string, cid: string, body: { name: string; topic?: string | null }) {
    return this.request<ChannelSummary>(channel(id, cid), body, { method: "PATCH" });
  }
  archiveChannel(id: string, cid: string) {
    return this.request<ChannelSummary>(channel(id, cid), undefined, { method: "DELETE" });
  }
  reopenTopic(id: string, tid: string) {
    return this.request<ChannelSummary>(
      team(id) + "/topics/" + encodeURIComponent(tid) + "/reopen",
      {},
      { method: "POST" },
    );
  }
  openDm(id: string, peer_user_id: string, signal: AbortSignal) {
    return this.request<ChannelSummary>(team(id) + "/dms", { peer_user_id }, { signal });
  }
  messages(id: string, cid: string, params: MessageQuery | undefined, signal: AbortSignal) {
    return this.request<MessagePage>(channel(id, cid) + "/messages" + query(params), undefined, {
      signal,
    });
  }
  sendMessage(id: string, cid: string, body: MessageInput) {
    return this.request<{
      id: string;
      seq: number;
      attachments: MessageAttachment[];
      requests: RequestCard<string | null>[];
      self_trigger_requests: SelfTriggerRequest[];
    }>(channel(id, cid) + "/messages", body);
  }
  editMessage(id: string, cid: string, mid: string, body: string) {
    return this.request<{ id: string; body: string; edit_version: number; edited_at: string }>(
      channel(id, cid) + "/messages/" + mid,
      { body },
      { method: "PATCH" },
    );
  }
  deleteMessage(id: string, cid: string, mid: string) {
    return this.request<{ id: string; deleted_at: string; closed_request_ids: string[] }>(
      channel(id, cid) + "/messages/" + mid,
      undefined,
      {
        method: "DELETE",
      },
    );
  }
  read(id: string, cid: string, seq: number, signal: AbortSignal) {
    return this.request<Pick<ChannelSummary, "last_read_seq" | "unread_mention_count">>(
      channel(id, cid) + "/read",
      { seq },
      { signal },
    );
  }
  pending(id: string, signal: AbortSignal) {
    return this.request<{ items: InboxItem[] }>(
      "/inbox?status=pending&team_id=" + encodeURIComponent(id),
      undefined,
      { signal },
    );
  }
  summary(filters: SummaryFilters, signal: AbortSignal) {
    return this.request<InboxSummary>("/inbox/summary" + query(filters), undefined, { signal });
  }
  resolveRequest(id: string, rid: string, action: "withdraw" | "dismiss") {
    return this.request<{ status: "dismissed" }>(
      team(id) + "/requests/" + rid + "/" + action,
      {},
      { method: "POST" },
    );
  }
  verify(id: string, rid: string, target: Target) {
    return this.request<{
      attachments: MessageAttachment[];
      content: string;
      target_device_id: string;
      target_local_bot_id: string;
    }>(team(id) + "/requests/" + rid + "/verify-delivery", target);
  }
  receipt(
    id: string,
    rid: string,
    body: Target & { delivered_prompt_text: string; local_bot_message_id: string },
  ) {
    return this.request<{ status: "delivered" | "returned" }>(
      team(id) + "/requests/" + rid + "/receipt",
      body,
    );
  }
  dismissOnboarding(id: string) {
    return this.request<{ onboarding_dismissed_at: string }>(team(id) + "/onboarding/dismiss", {});
  }
  members(id: string, signal: AbortSignal) {
    return this.request<Members>(team(id) + "/members", undefined, { signal });
  }
  defaultBot(id: string, signal: AbortSignal) {
    return this.request<DefaultBot>(team(id) + "/me/default-bot", undefined, { signal });
  }
  setDefaultBot(id: string, body: BotChoice | { bot: null }) {
    return this.request<DefaultBot>(team(id) + "/me/default-bot", body, { method: "PUT" });
  }
  addBot(id: string, body: BotChoice) {
    return this.request<{ id: string }>(team(id) + "/bots", body);
  }
  removeBot(id: string, bid: string) {
    return this.request<{ id: string }>(team(id) + "/bots/" + bid, undefined, { method: "DELETE" });
  }
  presence(id: string, preference: PresencePreference, signal: AbortSignal) {
    return this.request<{ preference: PresencePreference }>(
      team(id) + "/me/presence",
      { preference },
      { method: "PATCH", signal },
    );
  }
  profile(id: string, body: { name: string; description: string }) {
    return this.request<Profile>(team(id), body, { method: "PATCH" });
  }
  avatar(id: string, file?: File) {
    return this.request<Profile>(team(id) + "/avatar", file, { method: file ? "PUT" : "DELETE" });
  }
  invites(id: string, signal: AbortSignal) {
    return this.request<{ invites: TeamInvite[] }>(team(id) + "/invites", undefined, { signal });
  }
  createInvite(id: string, body: Pick<TeamInvite, "label" | "expires_at" | "max_uses">) {
    return this.request<Invite>(team(id) + "/invites", body);
  }
  revokeInvite(id: string, iid: string) {
    return this.request<{ id: string }>(team(id) + "/invites/" + iid, undefined, {
      method: "DELETE",
    });
  }
  preview(code: string) {
    return this.request<InvitePreview>(invite(code));
  }
  join(code: string) {
    return this.request<{ team_id: string; channel_id: string }>(invite(code) + "/join", {});
  }
  transfer(id: string, member_user_id: string) {
    return this.request<{ owner_user_id: string }>(team(id) + "/transfer-owner", {
      member_user_id,
    });
  }
  removeMember(id: string, uid: string) {
    return this.request<{ kickUserId: string }>(team(id) + "/members/" + uid, undefined, {
      method: "DELETE",
    });
  }
  archiveTeam(id: string) {
    return this.request<{ disconnectAll: true }>(team(id) + "/archive", {});
  }
  deleteTeam(id: string) {
    return this.request<{ disconnectAll: true }>(team(id), undefined, { method: "DELETE" });
  }
  discardFile(id: string, fid: string) {
    return this.request<{ id: string }>(filePath(id, fid), undefined, { method: "DELETE" });
  }
  reserveFile(
    id: string,
    cid: string,
    body: Omit<AttachmentSummary, "id"> & { sha256: string; width?: number; height?: number },
  ) {
    return this.request<{ file_id: string; upload_url: string | null }>(
      channelFilesPath(id, cid),
      body,
    );
  }
  downloadTicket(id: string, fid: string) {
    return this.request<{ download_url: string }>(filePath(id, fid) + "/download-ticket", {});
  }
}
