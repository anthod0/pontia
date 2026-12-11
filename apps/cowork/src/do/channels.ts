import { assertSecretFree } from "@pontia/cowork-contract/secret-scan";
import type { ChannelKind } from "@pontia/cowork-contract/enums";
import { v7 } from "uuid";
import { fail } from "../types";
import type { Outbox } from "./outbox";
import { assertActiveMember, assertChannelAccess, assertOwner } from "./permissions";
import { closePendingWhere } from "./request-closer";

type Channel = {
  id: string;
  kind: ChannelKind;
  slug: string | null;
  name: string | null;
  topic: string | null;
  is_default: number;
  created_at: string;
  last_message_seq: number;
  archived_at: string | null;
  archived_by: string | null;
  last_read_seq: number;
  unread_count: number;
  unread_mention_count: number;
  peer_user_id: string | null;
};

const channelQuery = `SELECT c.id,c.kind,c.slug,c.name,c.topic,c.is_default,c.created_at,
  c.last_message_seq,c.archived_at,c.archived_by,coalesce(m.last_read_seq,0) AS last_read_seq,
  max(0,c.last_message_seq-coalesce(m.last_read_seq,0)) AS unread_count,
  coalesce(m.unread_mention_count,0) AS unread_mention_count,
  CASE WHEN c.kind='dm' THEN (SELECT user_id FROM channel_members
    WHERE channel_id=c.id AND user_id<>m.user_id) END AS peer_user_id
  FROM channels c LEFT JOIN channel_members m ON m.channel_id=c.id AND m.user_id=?
  WHERE (c.kind<>'dm' OR m.user_id IS NOT NULL)`;

export function getChannel(sql: SqlStorage, userId: string, id: string) {
  return sql.exec<Channel>(channelQuery + " AND c.id=?", userId, id).one();
}

export function listChannels(sql: SqlStorage, userId: string) {
  assertActiveMember(sql, userId);
  return memberChannels(sql, userId);
}

export function memberChannels(sql: SqlStorage, userId: string) {
  return sql
    .exec<Channel>(
      channelQuery +
        " AND c.kind<>'topic' AND c.archived_at IS NULL ORDER BY c.is_default DESC,c.created_at,c.id",
      userId,
    )
    .toArray();
}

export function createChannel(
  out: Outbox,
  userId: string,
  input: { kind?: "channel" | "forum"; name: string; slug?: string; topic?: string },
) {
  return out.transaction(() => {
    assertActiveMember(out.sql, userId);
    const id = v7();
    const normalized = input.name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "")
      .slice(0, 48);
    const base = input.slug ?? (normalized.length >= 3 ? normalized : "channel");
    let slug = base;
    for (
      let n = 2;
      out.sql.exec("SELECT id FROM channels WHERE slug=?", slug).toArray().length;
      n++
    ) {
      if (input.slug) fail("conflict");
      const suffix = "-" + n;
      slug = base.slice(0, 48 - suffix.length) + suffix;
    }
    out.sql.exec(
      "INSERT INTO channels(id,kind,name,slug,topic,is_default,created_by) VALUES(?,?,?,?,?,0,?)",
      id,
      input.kind ?? "channel",
      input.name,
      slug,
      input.topic ?? null,
      userId,
    );
    out.sql.exec("INSERT INTO channel_members(channel_id,user_id) VALUES(?,?)", id, userId);
    return {
      channel: getChannel(out.sql, userId, id),
      event: { type: "channel.created", channel_id: id } as const,
    };
  });
}

function assertChannelManager(
  sql: SqlStorage,
  userId: string,
  channel: ReturnType<typeof assertChannelAccess>,
) {
  if (channel.kind !== "topic" || channel.created_by !== userId) assertOwner(sql, userId);
}

function topicParentArchived(sql: SqlStorage, topicId: string) {
  return (
    sql
      .exec<{ archived_at: string | null }>(
        "SELECT p.archived_at FROM channels t JOIN channels p ON p.id=t.parent_channel_id WHERE t.id=?",
        topicId,
      )
      .one().archived_at !== null
  );
}

export function updateChannel(
  out: Outbox,
  userId: string,
  cid: string,
  input: { name?: string; topic?: string },
) {
  const channel = assertChannelAccess(out.sql, userId, cid, { allowArchived: true });
  if (channel.archived_at && (channel.kind !== "topic" || topicParentArchived(out.sql, cid)))
    fail("channel_archived");
  if (channel.kind === "topic" && (!input.name || input.topic !== undefined)) fail("invalid_input");
  assertChannelManager(out.sql, userId, channel);
  if (channel.kind === "dm") fail("invalid_input");
  if (channel.kind === "topic" && input.name) assertSecretFree(input.name);
  out.sql.exec(
    "UPDATE channels SET name=coalesce(?,name),topic=coalesce(?,topic) WHERE id=?",
    input.name ?? null,
    input.topic ?? null,
    cid,
  );
  return {
    channel: getChannel(out.sql, userId, cid),
    event: { type: "channel.updated", channel_id: cid } as const,
  };
}

export function archiveChannel(out: Outbox, userId: string, cid: string) {
  return out.transaction(() => {
    const channel = assertChannelAccess(out.sql, userId, cid, { allowArchived: true });
    assertChannelManager(out.sql, userId, channel);
    if (channel.archived_at) fail("channel_archived");
    if (channel.kind === "dm") fail("invalid_input");
    const current = getChannel(out.sql, userId, cid);
    if (current.is_default) fail("invalid_state");
    const archived = out.sql
      .exec<{ id: string; last_message_seq: number }>(
        "UPDATE channels SET archived_at=?,archived_by=? WHERE (id=? OR parent_channel_id=?) AND archived_at IS NULL RETURNING id,last_message_seq",
        new Date().toISOString(),
        userId,
        cid,
        cid,
      )
      .toArray();
    for (const item of archived) {
      const members = out.sql
        .exec<{ user_id: string }>(
          "UPDATE channel_members SET unread_mention_count=0 WHERE channel_id=? RETURNING user_id",
          item.id,
        )
        .toArray();
      for (const { user_id } of members) {
        out.attentionClearByChannel(user_id, item.id, item.last_message_seq);
        out.membership(user_id);
      }
      closePendingWhere(out, "channel_id=?", [item.id], "channel_archived");
    }
    return {
      channel: getChannel(out.sql, userId, cid),
      events: archived.map(({ id }) => ({ type: "channel.archived", channel_id: id }) as const),
    };
  });
}

export function reopenTopic(out: Outbox, userId: string, cid: string) {
  const channel = assertChannelAccess(out.sql, userId, cid, { allowArchived: true });
  if (channel.kind !== "topic") fail("invalid_input");
  assertChannelManager(out.sql, userId, channel);
  if (topicParentArchived(out.sql, cid)) fail("invalid_state");
  out.sql.exec("UPDATE channels SET archived_at=NULL,archived_by=NULL WHERE id=?", cid);
  return {
    channel: getChannel(out.sql, userId, cid),
    event: { type: "channel.updated", channel_id: cid } as const,
  };
}

export function createOrGetDm(out: Outbox, userId: string, peerUserId: string) {
  return out.transaction(() => {
    assertActiveMember(out.sql, userId);
    if (peerUserId === userId) fail("invalid_input");
    assertActiveMember(out.sql, peerUserId);
    const pair = [userId, peerUserId].sort().join(":");
    const existing = out.sql
      .exec<{ id: string }>("SELECT id FROM channels WHERE dm_pair_key=?", pair)
      .toArray()[0];
    if (existing) return { channel: getChannel(out.sql, userId, existing.id), event: null };
    const id = v7();
    out.sql.exec(
      "INSERT INTO channels(id,kind,dm_pair_key,created_by,is_default) VALUES(?,'dm',?,?,0)",
      id,
      pair,
      userId,
    );
    out.sql.exec(
      "INSERT INTO channel_members(channel_id,user_id) VALUES(?,?),(?,?)",
      id,
      userId,
      id,
      peerUserId,
    );
    return {
      channel: getChannel(out.sql, userId, id),
      event: { type: "channel.created", channel_id: id } as const,
    };
  });
}

export function markChannelRead(out: Outbox, userId: string, cid: string, seq: number) {
  return out.transaction(() => {
    const channel = assertChannelAccess(out.sql, userId, cid);
    const { last_read_seq } = out.sql
      .exec<{ last_read_seq: number }>(
        `INSERT INTO channel_members(channel_id,user_id,last_read_seq,last_read_at)
      SELECT id,?,min(?,last_message_seq),? FROM channels WHERE id=?
      ON CONFLICT(channel_id,user_id) DO UPDATE SET last_read_seq=max(last_read_seq,excluded.last_read_seq),
        last_read_at=excluded.last_read_at RETURNING last_read_seq`,
        userId,
        seq,
        new Date().toISOString(),
        cid,
      )
      .one();
    const result = refreshUnreadCount(out, userId, cid, channel.kind, last_read_seq);
    out.attentionClearByChannel(userId, cid, last_read_seq);
    out.membership(userId, channel.kind === "topic" ? undefined : cid);
    return result;
  });
}

export function refreshUnreadCount(
  out: Outbox,
  userId: string,
  cid: string,
  kind: string,
  last_read_seq: number,
) {
  return out.sql
    .exec<{ last_read_seq: number; unread_mention_count: number }>(
      `UPDATE channel_members SET unread_mention_count=(
      SELECT count(*) FROM message_mentions mm JOIN messages msg ON msg.id=mm.message_id
      WHERE mm.channel_id=? AND mm.target_kind='user' AND mm.target_id=? AND mm.message_seq>?
        AND msg.deleted_at IS NULL AND msg.sender_user_id<>?
        AND NOT EXISTS (SELECT 1 FROM inbox_requests r WHERE r.source_message_id=mm.message_id
          AND r.mention_kind='user' AND r.owner_user_id=?)) + (
        SELECT count(*) FROM messages WHERE ?='dm' AND channel_id=? AND kind='user'
          AND sender_user_id<>? AND deleted_at IS NULL AND seq>?)
      WHERE channel_id=? AND user_id=? RETURNING last_read_seq,unread_mention_count`,
      cid,
      userId,
      last_read_seq,
      userId,
      userId,
      kind,
      cid,
      userId,
      last_read_seq,
      cid,
      userId,
    )
    .one();
}
