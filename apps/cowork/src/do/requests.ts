import type { MentionKind } from "@pontia/cowork-contract/enums";
import { fail } from "../types";
import type { ContextMessage, ReturnInput } from "@pontia/cowork-contract/rpc";
import type { ContextInput, Delivery, Receipt } from "../validation";
import * as files from "./files";
import type { FileInput } from "../validation";
import { append } from "./messages";
import type { Outbox } from "./outbox";
import { assertActiveMember, assertChannelAccess } from "./permissions";
import { closeRequest } from "./request-closer";
export { closeRequest };

type RequestRow = {
  id: string;
  owner_user_id: string;
  channel_id: string;
  sender_user_id: string;
  status: string;
  target_team_bot_id: string;
  expires_at: string;
  latest_message_version: number;
  original_team_bot_id: string;
  source_message_id: string;
  mention_kind: MentionKind;
  delivery_lease_until: number;
  reviewed_message_version: number | null;
  local_bot_message_id: string | null;
  reviewed_instructions_json: string;
  owner_instruction: string | null;
};
function owned(sql: SqlStorage, user: string, id: string) {
  assertActiveMember(sql, user);
  const r =
    sql.exec<RequestRow>("SELECT * FROM inbox_requests WHERE id=?", id).toArray()[0] ??
    fail("not_found");
  if (r.owner_user_id !== user) fail("forbidden");
  return r;
}
function pending(r: RequestRow) {
  if (r.status !== "pending") fail("invalid_state");
  if (Date.parse(r.expires_at) <= Date.now()) fail("request_expired");
}
function checkVersion(r: RequestRow, version: number) {
  if (r.latest_message_version !== version) fail("version_conflict");
}
function deliveryBot(sql: SqlStorage, r: RequestRow, id: string) {
  return (
    sql
      .exec<{ id: string; device_id: string; local_bot_id: string }>(
        `SELECT id,device_id,local_bot_id FROM team_bots
    WHERE owner_user_id=? AND id=? AND archived=0 AND (is_team_member=1 OR (id=? AND is_default_for_owner=1))`,
        r.owner_user_id,
        id,
        r.original_team_bot_id,
      )
      .toArray()[0] ?? fail("invalid_state")
  );
}
function attachments(sql: SqlStorage, mid: string) {
  return sql
    .exec<files.FileRow>("SELECT * FROM team_files WHERE message_id=? ORDER BY sort_order,id", mid)
    .toArray()
    .map(files.metadata);
}
export function requestContext(
  sql: SqlStorage,
  { userId, requestId, limit, before }: ContextInput,
) {
  const r = owned(sql, userId, requestId);
  if (r.status !== "delivered" && r.status !== "returned") fail("invalid_state");
  assertChannelAccess(sql, userId, r.channel_id);
  const anchor =
    sql
      .exec<{ seq: number }>(
        `SELECT cursor.seq FROM messages source JOIN messages cursor ON cursor.channel_id=source.channel_id
    WHERE source.channel_id=? AND source.id=? AND cursor.id=? AND cursor.seq<=source.seq`,
        r.channel_id,
        r.source_message_id,
        before ?? r.source_message_id,
      )
      .toArray()[0] ?? fail("invalid_input");
  const contextMessage = `SELECT m.id, m.created_at, m.body,
      coalesce(b.name, u.display_name, m.sender_user_id, 'System') AS sender
    FROM messages m LEFT JOIN team_members u ON u.user_id=m.sender_user_id
    LEFT JOIN inbox_requests r ON r.id=m.source_request_id AND r.mention_kind='team_bot'
    LEFT JOIN team_bots b ON b.id=r.original_team_bot_id`;
  const rows = sql
    .exec<ContextMessage>(
      `${contextMessage} WHERE m.channel_id=? AND m.seq<=? AND m.deleted_at IS NULL ORDER BY m.seq DESC LIMIT ?`,
      r.channel_id,
      before === undefined ? anchor.seq : anchor.seq - 1,
      limit + 1,
    )
    .toArray();
  const has_more = rows.length > limit;
  const messages = rows.slice(0, limit).reverse();
  if (!has_more) {
    const opening = sql
      .exec<ContextMessage>(
        `${contextMessage} JOIN channels topic ON topic.opening_message_id=m.id
      WHERE topic.id=? AND m.channel_id=topic.parent_channel_id AND m.deleted_at IS NULL`,
        r.channel_id,
      )
      .toArray();
    messages.unshift(...opening);
  }
  return { messages, has_more, next_before: has_more ? messages[0].id : null };
}
export function reserveReturnFiles(
  sql: SqlStorage,
  user: string,
  id: string,
  inputs: FileInput[],
  quota: number,
) {
  const r = owned(sql, user, id);
  if (r.status !== "delivered") fail("invalid_state");
  return inputs.map((input) => files.reserve(sql, user, r.channel_id, input, quota, id));
}
function deliveryFields(sql: SqlStorage, r: RequestRow) {
  const sender = assertActiveMember(sql, r.sender_user_id);
  const { name, kind, channel, body } = sql
    .exec<{ name: string; kind: "channel" | "dm" | "topic"; channel: string; body: string }>(
      `SELECT t.name,c.kind,coalesce(p.name || ' / ' || c.name,c.name,'DM') AS channel,m.body
    FROM messages m JOIN channels c ON c.id=m.channel_id LEFT JOIN channels p ON p.id=c.parent_channel_id CROSS JOIN team_meta t WHERE m.id=?`,
      r.source_message_id,
    )
    .one();
  return {
    request_id: r.id,
    team_name: name,
    channel_kind: kind,
    channel_name: kind === "dm" ? null : channel,
    sender_name: sender.display_name ?? sender.user_id,
    body,
  };
}
type Review = { target: string; instruction: string };
function reviews(r: RequestRow) {
  return JSON.parse(r.reviewed_instructions_json) as Review[];
}
export function verify(out: Outbox, user: string, id: string, input: Delivery) {
  const sql = out.sql,
    r = owned(sql, user, id);
  pending(r);
  checkVersion(r, input.expected_message_version);
  assertChannelAccess(sql, user, r.channel_id);
  const bot = deliveryBot(sql, r, input.target_team_bot_id);
  if (r.delivery_lease_until > Date.now()) fail("delivery_in_progress");
  const sourceFiles = attachments(sql, r.source_message_id);
  const fields = deliveryFields(sql, r);
  const allowed = reviews(r).filter(
    (review) => review.target !== bot.id || review.instruction !== input.owner_instruction,
  );
  allowed.push({ target: bot.id, instruction: input.owner_instruction });
  sql.exec(
    "UPDATE inbox_requests SET reviewed_message_version=?,reviewed_instructions_json=?,delivery_lease_until=? WHERE id=?",
    r.latest_message_version,
    JSON.stringify(allowed.slice(-5)),
    Date.now() + 30_000,
    id,
  );
  return {
    ...fields,
    owner_instruction: input.owner_instruction,
    attachments: sourceFiles,
    target_device_id: bot.device_id,
    target_local_bot_id: bot.local_bot_id,
    target_team_bot_id: bot.id,
    expected_message_version: r.latest_message_version,
  };
}
export function receipt(out: Outbox, user: string, id: string, input: Receipt) {
  const r = owned(out.sql, user, id);
  checkVersion(r, input.expected_message_version);
  if (
    (r.status === "delivered" || r.status === "returned") &&
    r.target_team_bot_id === input.target_team_bot_id &&
    r.local_bot_message_id === input.local_bot_message_id &&
    r.owner_instruction === input.owner_instruction
  )
    return { status: r.status };
  pending(r);
  assertChannelAccess(out.sql, user, r.channel_id);
  if (r.reviewed_message_version !== r.latest_message_version) fail("invalid_state");
  const bot = deliveryBot(out.sql, r, input.target_team_bot_id);
  if (
    !reviews(r).some(
      (review) => review.target === bot.id && review.instruction === input.owner_instruction,
    )
  )
    fail("invalid_state");
  const now = new Date().toISOString();
  out.sql.exec(
    `UPDATE inbox_requests SET status='delivered',state_sync_seq=(SELECT sync_epoch FROM team_meta),reviewed_instructions_json='[]',
    owner_instruction=?,local_bot_message_id=?,target_team_bot_id=?,target_device_id=?,target_local_bot_id=?,delivered_at=?,updated_at=? WHERE id=?`,
    input.owner_instruction,
    input.local_bot_message_id,
    bot.id,
    bot.device_id,
    bot.local_bot_id,
    now,
    now,
    id,
  );
  out.request(id);
  return { status: "delivered" };
}
export function withdraw(out: Outbox, user: string, id: string) {
  assertActiveMember(out.sql, user);
  const r =
    out.sql.exec<RequestRow>("SELECT * FROM inbox_requests WHERE id=?", id).toArray()[0] ??
    fail("not_found");
  if (r.sender_user_id !== user) fail("forbidden");
  pending(r);
  closeRequest(out, id, "withdrawn");
  return { status: "dismissed" };
}
export function dismiss(out: Outbox, user: string, id: string, rejection: string | null) {
  pending(owned(out.sql, user, id));
  closeRequest(out, id, "rejected", rejection);
  return { status: "dismissed" };
}
export function publish(out: Outbox, input: ReturnInput) {
  const sql = out.sql,
    r = owned(sql, input.userId, input.requestId);
  assertChannelAccess(sql, input.userId, r.channel_id);
  const identity = {
    mention_kind: r.mention_kind,
    sender_user_id: r.owner_user_id,
    sender_team_bot_id: r.mention_kind === "user" ? null : r.original_team_bot_id,
    sender_left: !sql
      .exec("SELECT 1 FROM team_members WHERE user_id=? AND status='active'", r.sender_user_id)
      .toArray().length,
  };
  if (r.status === "returned") {
    const msg =
      sql
        .exec<{ id: string; seq: number }>(
          "SELECT id,seq FROM messages WHERE source_request_id=? AND body=? AND deleted_at IS NULL",
          r.id,
          input.body,
        )
        .toArray()[0] ?? fail("invalid_state");
    const bound = attachments(sql, msg.id);
    const ids = new Set(input.attachmentIds);
    if (ids.size !== bound.length || bound.some((file) => !ids.has(file.id))) fail("invalid_state");
    return { ...identity, ...msg, attachments: bound };
  }
  if (r.status !== "delivered") fail("invalid_state");
  const msg = append(sql, input.userId, r.channel_id, input.body, [], {
    bot: r.target_team_bot_id,
    request: r.id,
  });
  const now = new Date().toISOString();
  sql.exec(
    "UPDATE inbox_requests SET status='returned',state_sync_seq=(SELECT sync_epoch FROM team_meta),updated_at=?,resolved_at=? WHERE id=?",
    now,
    now,
    r.id,
  );
  out.request(r.id);
  const bound = files.bind(
    sql,
    input.userId,
    r.channel_id,
    msg.id,
    input.attachmentIds ?? [],
    r.id,
  );
  return { ...msg, ...identity, attachments: bound };
}
