import { assertSecretFree } from "@pontia/cowork-contract/secret-scan";
import type { AttentionKind } from "@pontia/cowork-contract/enums";
import { messageTopics } from "./topic-queries";
import { refreshUnreadCount } from "./channels";
import * as files from "./files";
import { v7 } from "uuid";
import { fail } from "../types";
import type { WsServerEvent } from "@pontia/cowork-contract/ws";
import type { MessageInput, Paging } from "../validation";
import type { Outbox } from "./outbox";
import { assertActiveMember, assertChannelAccess } from "./permissions";
import { closePendingWhere } from "./request-closer";

export function channel(sql: SqlStorage, cid: string) {
  return (
    sql
      .exec<{ id: string; name: string }>(
        "SELECT id,name FROM channels WHERE id=? AND archived_at IS NULL",
        cid,
      )
      .toArray()[0] ?? fail("not_found")
  );
}
export function append(
  sql: SqlStorage,
  user: string,
  cid: string,
  body: string,
  mentions: MessageInput["mentions"],
  options: {
    id?: string;
    replyTo?: string;
    bot?: string;
    request?: string;
    systemEvent?: { type: "topic_created"; topic_id: string };
  } = {},
) {
  const { id = v7(), replyTo = null, bot = null, request = null, systemEvent } = options;
  const now = new Date().toISOString();
  const { seq } = sql
    .exec<{ seq: number }>(
      "UPDATE channels SET last_message_seq=last_message_seq+1,last_message_id=?,last_message_at=? WHERE id=? RETURNING last_message_seq AS seq",
      id,
      now,
      cid,
    )
    .one();
  sql.exec(
    "INSERT INTO messages(id,channel_id,seq,created_epoch,kind,sender_user_id,body,mentions_json,sender_team_bot_id,source_request_id,reply_to,system_event_json) VALUES(?,?,?,(SELECT sync_epoch FROM team_meta),?,?,?,?,?,?,?,?)",
    id,
    cid,
    seq,
    systemEvent ? "system" : bot ? "bot_return" : "user",
    user,
    body,
    JSON.stringify(mentions),
    bot,
    request,
    replyTo,
    systemEvent ? JSON.stringify(systemEvent) : null,
  );
  return { id, seq };
}
type Mention = MessageInput["mentions"][number];
type Bot = { id: string; owner_user_id: string; device_id: string; local_bot_id: string };

function attention(
  out: Outbox,
  cid: string,
  target: string,
  kind: AttentionKind,
  msg: { id: string; seq: number },
  sender: { user_id: string; display_name: string | null },
  body: string,
) {
  const { team_id, name } = out.sql
    .exec<{ team_id: string; name: string }>(
      "SELECT team_id,coalesce(c.name,?) AS name FROM team_meta, channels c WHERE c.id=?",
      sender.display_name ?? sender.user_id,
      cid,
    )
    .one();
  const unread =
    kind === "dm"
      ? out.sql
          .exec<{ n: number }>(
            `SELECT count(*) AS n FROM messages m
    JOIN channel_members c ON c.channel_id=m.channel_id WHERE c.channel_id=? AND c.user_id=? AND m.seq>c.last_read_seq
    AND m.sender_user_id=? AND m.kind='user' AND m.deleted_at IS NULL`,
            cid,
            target,
            sender.user_id,
          )
          .one().n
      : 1;
  out.attentionUpsert({
    id: kind === "dm" ? [team_id, cid, target].join(":") : msg.id + ":" + target,
    user_id: target,
    channel_id: cid,
    channel_name: name,
    attention_kind: kind,
    message_id: msg.id,
    message_seq: msg.seq,
    actor_user_id: sender.user_id,
    actor_display_name: sender.display_name ?? sender.user_id,
    preview_text: body.slice(0, 140),
    unread_count: unread,
    updated_at: new Date().toISOString(),
  });
}

function messagePreview(body: string, attachments: { filename: string }[]) {
  return body.trim()
    ? body
    : attachments.length === 1
      ? "[Attachment] " + attachments[0].filename
      : `[${attachments.length} attachments]`;
}

function storedPreview(sql: SqlStorage, mid: string, body: string) {
  if (body.trim()) return body;
  const attachments = sql
    .exec<{ filename: string }>("SELECT filename FROM team_files WHERE message_id=?", mid)
    .toArray();
  if (!attachments.length) fail("invalid_input");
  return messagePreview(body, attachments);
}

export function sendMessage(
  out: Outbox,
  user: string,
  cid: string,
  input: MessageInput,
  messageId?: string,
) {
  const sql = out.sql;
  const c = assertChannelAccess(sql, user, cid);
  if (c.kind === "forum") fail("invalid_input");
  assertSecretFree(input.body);
  const sender = assertActiveMember(sql, user);
  if (
    input.reply_to &&
    !sql.exec("SELECT id FROM messages WHERE id=? AND channel_id=?", input.reply_to, cid).toArray()
      .length
  )
    fail("invalid_input");
  const mentions = [
    ...new Map(input.mentions.map((m) => [m.target_kind + ":" + m.target_id, m])).values(),
  ];
  const msg = append(sql, user, cid, input.body, mentions, {
    replyTo: input.reply_to,
    id: messageId,
  });
  const attachments = files.bind(sql, user, cid, msg.id, input.attachment_ids ?? []);
  const preview = messagePreview(input.body, attachments);
  const targets = new Map<string, { bot: Bot; kind: Mention["target_kind"] }>();
  const wsEvents: WsServerEvent[] = [];
  const notify = (target: string, kind: AttentionKind) => {
    out.sql.exec(
      `INSERT INTO channel_members(channel_id,user_id,unread_mention_count) VALUES(?,?,1)
    ON CONFLICT(channel_id,user_id) DO UPDATE SET unread_mention_count=unread_mention_count+1`,
      cid,
      target,
    );
    attention(out, cid, target, kind, msg, sender, preview);
    out.membership(target);
    wsEvents.push({ type: "attention.updated", user_id: target, channel_id: cid });
  };
  for (const { target_kind, target_id } of mentions) {
    sql.exec(
      "INSERT INTO message_mentions VALUES(?,?,?,?,?)",
      msg.id,
      cid,
      msg.seq,
      target_kind,
      target_id,
    );
    let bot;
    if (target_kind === "team_bot") {
      bot =
        sql
          .exec<Bot>(
            "SELECT id,owner_user_id,device_id,local_bot_id FROM team_bots WHERE id=? AND is_team_member=1 AND archived=0",
            target_id,
          )
          .toArray()[0] ?? fail("invalid_input");
      assertChannelAccess(sql, bot.owner_user_id, cid);
    } else {
      if (target_id === user) continue;
      assertChannelAccess(sql, target_id, cid);
      bot = sql
        .exec<Bot>(
          "SELECT id,owner_user_id,device_id,local_bot_id FROM team_bots WHERE owner_user_id=? AND is_default_for_owner=1 AND archived=0",
          target_id,
        )
        .toArray()[0];
      if (!bot) {
        notify(target_id, "mention");
        continue;
      }
    }
    if (target_kind === "team_bot" || !targets.has(bot.id))
      targets.set(bot.id, { bot, kind: target_kind });
  }
  if (c.kind === "dm") {
    const peer = sql
      .exec<{ user_id: string }>(
        "SELECT user_id FROM channel_members WHERE channel_id=? AND user_id<>?",
        cid,
        user,
      )
      .one();
    notify(peer.user_id, "dm");
  }
  const self_trigger_requests = [];
  for (const { bot, kind } of targets.values()) {
    const id = v7();
    const self = bot.owner_user_id === user;
    sql.exec(
      `INSERT INTO inbox_requests(id,channel_id,source_message_id,sender_user_id,sender_role_snapshot,mention_kind,
      original_team_bot_id,target_team_bot_id,owner_user_id,target_device_id,target_local_bot_id,snapshot_body,is_self_trigger,expires_at,state_sync_seq)
      VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,(SELECT sync_epoch FROM team_meta))`,
      id,
      cid,
      msg.id,
      user,
      sender.role,
      kind,
      bot.id,
      bot.id,
      bot.owner_user_id,
      bot.device_id,
      bot.local_bot_id,
      input.body,
      Number(self),
      new Date(Date.now() + 7 * 86400000).toISOString(),
    );
    out.request(id);
    wsEvents.push({ type: "inbox.updated", owner_user_id: bot.owner_user_id, request_id: id });
    if (self)
      self_trigger_requests.push({
        request_id: id,
        target_team_bot_id: bot.id,
        target_device_id: bot.device_id,
        target_local_bot_id: bot.local_bot_id,
        latest_message_version: 1,
      });
  }
  const requests = sql
    .exec<Card>(`SELECT ${cardColumns} FROM inbox_requests r WHERE source_message_id=?`, msg.id)
    .toArray();
  wsEvents.unshift({
    type: "message.created",
    channel_id: cid,
    message_id: msg.id,
    seq: msg.seq,
    requests,
  });
  return { ...msg, attachments, requests, self_trigger_requests, wsEvents };
}

function mutableMessage(sql: SqlStorage, user: string, cid: string, mid: string) {
  const c = assertChannelAccess(sql, user, cid);
  const message =
    sql
      .exec<{ sender_user_id: string; deleted_at: string | null; kind: string; seq: number }>(
        "SELECT sender_user_id,deleted_at,kind,seq FROM messages WHERE id=? AND channel_id=?",
        mid,
        cid,
      )
      .toArray()[0] ?? fail("not_found");
  return { ...message, channelKind: c.kind };
}
export function editMessage(out: Outbox, user: string, cid: string, mid: string, body: string) {
  const m = mutableMessage(out.sql, user, cid, mid);
  if (m.sender_user_id !== user) fail("forbidden");
  if (m.deleted_at || m.kind !== "user") fail("invalid_state");
  assertSecretFree(body);
  const preview = storedPreview(out.sql, mid, body);
  out.editAttentionPreview(mid, preview.slice(0, 140));
  const edited_at = new Date().toISOString();
  const { edit_version } = out.sql
    .exec<{ edit_version: number }>(
      "UPDATE messages SET body=?,edited_at=?,edit_version=edit_version+1 WHERE id=? RETURNING edit_version",
      body,
      edited_at,
      mid,
    )
    .one();
  const updated = out.sql
    .exec<{ id: string }>(
      `UPDATE inbox_requests SET latest_message_version=?,state_sync_seq=(SELECT sync_epoch FROM team_meta),
    reviewed_message_version=NULL,reviewed_instructions_json='[]',updated_at=? WHERE source_message_id=? AND status='pending' RETURNING id`,
      edit_version,
      edited_at,
      mid,
    )
    .toArray();
  for (const { id } of updated) out.request(id);
  const wsEvents: WsServerEvent[] = [
    { type: "message.updated", channel_id: cid, message_id: mid, body, edit_version, edited_at },
  ];
  return { id: mid, body, edit_version, edited_at, wsEvents };
}
export function deleteMessage(out: Outbox, user: string, cid: string, mid: string) {
  const m = mutableMessage(out.sql, user, cid, mid);
  if (m.sender_user_id !== user && assertActiveMember(out.sql, user).role !== "owner")
    fail("forbidden");
  const deleted_at = m.deleted_at ?? new Date().toISOString();
  out.sql.exec(
    "UPDATE messages SET body='',deleted_at=?,deleted_by=coalesce(deleted_by,?) WHERE id=?",
    deleted_at,
    user,
    mid,
  );
  out.sql.exec(
    `UPDATE inbox_requests SET snapshot_body='',owner_instruction=NULL,delivered_prompt_text=NULL,
       reviewed_instructions_json='[]' WHERE source_message_id=?`,
    mid,
  );
  out.redactMessage(mid);
  if (!m.deleted_at && m.kind === "user") {
    const recipients = out.sql
      .exec<{ user_id: string; last_read_seq: number; status: string }>(
        `SELECT c.user_id,c.last_read_seq,t.status FROM channel_members c JOIN team_members t ON t.user_id=c.user_id
       WHERE c.channel_id=? AND c.last_read_seq<? AND c.user_id<>? AND
       (?='dm' OR c.user_id IN (SELECT target_id FROM message_mentions WHERE message_id=? AND target_kind='user'))`,
        cid,
        m.seq,
        m.sender_user_id,
        m.channelKind,
        mid,
      )
      .toArray();
    for (const recipient of recipients) {
      refreshUnreadCount(out, recipient.user_id, cid, m.channelKind, recipient.last_read_seq);
      out.membership(recipient.user_id);
      if (m.channelKind !== "dm" || recipient.status !== "active") continue;
      const latest = out.sql
        .exec<{
          id: string;
          seq: number;
          body: string;
          user_id: string;
          display_name: string | null;
        }>(
          `SELECT m.id,m.seq,m.body,t.user_id,t.display_name FROM messages m JOIN team_members t ON t.user_id=m.sender_user_id
         WHERE m.channel_id=? AND m.sender_user_id=? AND m.kind='user' AND m.deleted_at IS NULL AND m.seq>?
         ORDER BY m.seq DESC LIMIT 1`,
          cid,
          m.sender_user_id,
          recipient.last_read_seq,
        )
        .toArray()[0];
      if (latest)
        attention(
          out,
          cid,
          recipient.user_id,
          "dm",
          latest,
          latest,
          storedPreview(out.sql, latest.id, latest.body),
        );
    }
  }
  const closed = closePendingWhere(out, "source_message_id=?", [mid], "source_deleted");
  return { id: mid, deleted_at, closed_request_ids: closed.map((r) => r.id) };
}

const cardColumns =
  "r.source_message_id,r.id AS request_id,r.mention_kind,CASE WHEN r.mention_kind='team_bot' THEN r.original_team_bot_id END AS target_team_bot_id,CASE WHEN r.mention_kind='user' THEN r.owner_user_id END AS target_user_id,r.is_self_trigger,r.rejection_reason,r.status,r.latest_message_version,r.close_reason";
type Card = {
  source_message_id: string;
  request_id: string;
  target_team_bot_id: string | null;
  target_user_id: string | null;
  mention_kind: Mention["target_kind"];
  is_self_trigger: number;
  rejection_reason: string | null;
  status: string;
  latest_message_version: number;
  close_reason: string | null;
};

export function listMessages(sql: SqlStorage, user: string, cid: string, p: Paging) {
  const channel = assertChannelAccess(sql, user, cid, { allowArchived: true });
  return messagePage(sql, channel, p);
}

export function messagePage(sql: SqlStorage, channel: { id: string; kind: string }, p: Paging) {
  const cid = channel.id;
  const after = p.after_seq !== undefined;
  const rows = sql
    .exec<{
      id: string;
      seq: number;
      system_event_json: string | null;
      mentions_json: string;
      body: string;
      kind: string;
      sender_user_id: string | null;
      mention_kind: Mention["target_kind"] | null;
      reply_to: string | null;
      deleted_at: string | null;
      edited_at: string | null;
      sender_team_bot_id: string | null;
      source_request_id: string | null;
      created_at: string;
      edit_version: number;
    }>(
      `SELECT m.id,m.seq,m.system_event_json,m.mentions_json,CASE WHEN m.deleted_at IS NULL THEN m.body ELSE '' END AS body,m.kind,m.sender_user_id,
        CASE WHEN r.mention_kind='team_bot' THEN r.original_team_bot_id END AS sender_team_bot_id,r.mention_kind,
        m.source_request_id,m.created_at,m.edit_version,m.reply_to,m.edited_at,m.deleted_at FROM messages m LEFT JOIN inbox_requests r ON r.id=m.source_request_id WHERE m.channel_id=? AND seq ${after ? ">" : "<"} ? ORDER BY seq ${after ? "ASC" : "DESC"} LIMIT ?`,
      cid,
      p.after_seq ?? p.cursor ?? Number.MAX_SAFE_INTEGER,
      p.limit,
    )
    .toArray();
  if (!after) rows.reverse();
  const topics = new Map(
    (channel.kind === "channel" && rows.length
      ? messageTopics(
          sql,
          rows.map((row) => row.id),
        )
      : []
    ).map((topic) => [topic.parent_message_id, topic]),
  );
  const cards = sql
    .exec<Card>(
      `SELECT ${cardColumns} FROM inbox_requests r WHERE source_message_id IN (SELECT value FROM json_each(?))`,
      JSON.stringify(rows.map((m) => m.id)),
    )
    .toArray();
  const attachments = sql
    .exec<files.FileRow>(
      "SELECT * FROM team_files WHERE message_id IN (SELECT value FROM json_each(?)) ORDER BY sort_order,id",
      JSON.stringify(rows.map((m) => m.id)),
    )
    .toArray();
  const { sync_seq } = sql
    .exec<{ sync_seq: number }>("SELECT sync_epoch AS sync_seq FROM team_meta")
    .one();
  const updates = after
    ? sql
        .exec<Card>(
          `SELECT ${cardColumns} FROM inbox_requests r JOIN messages m ON m.id=r.source_message_id
    WHERE r.channel_id=? AND m.seq<=? AND r.state_sync_seq>coalesce(?,(SELECT created_epoch FROM messages WHERE channel_id=? AND seq=?),0)
    ORDER BY r.state_sync_seq,m.seq,r.id`,
          cid,
          p.after_seq!,
          p.after_sync_seq ?? null,
          cid,
          p.after_seq!,
        )
        .toArray()
    : [];
  return {
    sync_seq,
    request_updates: updates,
    messages: rows.map(({ mentions_json, system_event_json, ...m }) => ({
      ...m,
      topic: topics.get(m.id) ?? null,
      system_event: system_event_json ? JSON.parse(system_event_json) : null,
      mentions: JSON.parse(mentions_json) as MessageInput["mentions"],
      attachments: attachments.filter((f) => f.message_id === m.id).map(files.metadata),
      requests: cards.filter((card) => card.source_message_id === m.id),
    })),
  };
}
