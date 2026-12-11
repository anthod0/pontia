import { assertSecretFree } from "@pontia/cowork-contract/secret-scan";
import type { TopicStatus } from "@pontia/cowork-contract/dto";
import { v7 } from "uuid";
import type { WsServerEvent } from "@pontia/cowork-contract/ws";
import type { TopicInput } from "../validation";
import { fail } from "../types";
import { getChannel } from "./channels";
import { append, listMessages, sendMessage } from "./messages";
import type { Outbox } from "./outbox";
import { assertChannelAccess } from "./permissions";
import { topicPage, topicSummary } from "./topic-queries";

export function listTopics(
  sql: SqlStorage,
  user: string,
  cid: string,
  limit: number,
  cursor?: string,
  status?: TopicStatus,
) {
  const parent = assertChannelAccess(sql, user, cid);
  if (parent.kind !== "forum" && parent.kind !== "channel") fail("invalid_input");
  return topicPage(sql, cid, limit, cursor, status);
}

export function topicDetail(sql: SqlStorage, user: string, id: string) {
  const channel = assertChannelAccess(sql, user, id, { allowArchived: true });
  if (channel.kind !== "topic") fail("not_found");
  const topic = topicSummary(sql, id);
  const opening = sql
    .exec<{ channel_id: string; seq: number }>(
      "SELECT channel_id,seq FROM messages WHERE id=?",
      topic.opening_message_id,
    )
    .one();
  const [opening_message] = listMessages(sql, user, opening.channel_id, {
    cursor: opening.seq + 1,
    limit: 1,
  }).messages;
  return { topic, opening_message, parent_channel: getChannel(sql, user, topic.parent_channel_id) };
}

export function createTopic(
  out: Outbox,
  user: string,
  cid: string,
  input: TopicInput,
  events: WsServerEvent[],
) {
  const sql = out.sql;
  const parent = assertChannelAccess(sql, user, cid);
  if (parent.kind !== "forum" && parent.kind !== "channel") fail("invalid_input");
  assertSecretFree(input.name);
  const id = v7();
  let parentMessage: string | null = null;
  const opening = input.parent_message_id ?? v7();
  if (input.parent_message_id !== undefined) {
    if (parent.kind !== "channel") fail("invalid_input");
    const existing = sql
      .exec<{ topic_id: string }>(
        "SELECT id AS topic_id FROM channels WHERE parent_channel_id=? AND parent_message_id=?",
        cid,
        opening,
      )
      .toArray()[0];
    if (existing) return { error: "conflict", topic_id: existing.topic_id } as const;
    if (
      !sql
        .exec(
          "SELECT id FROM messages WHERE channel_id=? AND id=? AND deleted_at IS NULL AND kind IN ('user','bot_return')",
          cid,
          opening,
        )
        .toArray().length
    )
      fail("invalid_input");
    parentMessage = opening;
  } else if (parent.kind === "channel") {
    const announcement = append(sql, user, cid, input.name, [], {
      systemEvent: {
        type: "topic_created",
        topic_id: id,
      },
    });
    parentMessage = announcement.id;
    events.push({
      type: "message.created",
      channel_id: cid,
      message_id: announcement.id,
      seq: announcement.seq,
    });
  }
  sql.exec(
    `INSERT INTO channels(id,kind,name,created_by,is_default,parent_channel_id,parent_message_id,opening_message_id)
    VALUES(?,'topic',?,?,0,?,?,?)`,
    id,
    input.name,
    user,
    cid,
    parentMessage,
    opening,
  );
  events.push({ type: "channel.created", channel_id: id });
  if (input.parent_message_id === undefined) {
    if (input.attachment_ids?.length)
      sql.exec(
        `UPDATE team_files SET channel_id=? WHERE
      (channel_id=? OR (?='forum' AND channel_id IN (SELECT id FROM channels WHERE kind='channel' AND archived_at IS NULL)))
      AND uploader_user_id=?
      AND status='uploaded' AND source_request_id IS NULL AND id IN (SELECT value FROM json_each(?))`,
        id,
        cid,
        parent.kind,
        user,
        JSON.stringify(input.attachment_ids),
      );
    const sent = sendMessage(out, user, id, input, opening);
    events.push(...sent.wsEvents);
    return { ...topicDetail(sql, user, id), self_trigger_requests: sent.self_trigger_requests };
  }
  return topicDetail(sql, user, id);
}
