import { fail, type ReturnInput } from "../types";
import type { Delivery, Receipt } from "../validation";
import { containsSensitiveContent } from "../sensitive-scanner";
import { member, channel, append } from "./messages";
import type { Outbox } from "./outbox";
type RequestRow = {
  id: string;
  owner_user_id: string;
  channel_id: string;
  sender_user_id: string;
  status: string;
  target_team_bot_id: string;
  target_device_id: string;
  target_local_bot_id: string;
  expires_at: string;
  latest_message_version: number;
  snapshot_body: string;
  reviewed_message_version: number | null;
  local_bot_message_id: string | null;
  reviewed_instructions_json: string;
  delivered_prompt_text: string | null;
};
function owned(sql: SqlStorage, user: string, id: string) {
  member(sql, user);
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
function target(r: RequestRow, input: Delivery | Receipt) {
  if (r.target_team_bot_id !== input.target_team_bot_id) fail("invalid_input");
  if (r.latest_message_version !== input.expected_message_version) fail("version_conflict");
}
function deliveryPrompt(sql: SqlStorage, r: RequestRow) {
  const sender = member(sql, r.sender_user_id),
    c = channel(sql, r.channel_id);
  const team = sql.exec<{ name: string }>("SELECT name FROM team_meta").one();
  return (instruction: string) =>
    [
      team.name + " #" + c.name,
      sender.display_name ?? sender.user_id,
      r.snapshot_body,
      instruction,
      "pontia cowork reply --request-id " + r.id,
    ]
      .filter(Boolean)
      .join("\n\n");
}
export function verify(out: Outbox, user: string, id: string, input: Delivery) {
  const sql = out.sql,
    r = owned(sql, user, id);
  pending(r);
  target(r, input);

  if (
    !sql
      .exec(
        "SELECT id FROM team_bots WHERE id=? AND owner_user_id=? AND is_team_member=1",
        r.target_team_bot_id,
        user,
      )
      .toArray().length
  )
    fail("invalid_state");
  const content = deliveryPrompt(sql, r)(input.owner_instruction);
  sql.exec(
    "UPDATE inbox_requests SET reviewed_message_version=?,reviewed_instructions_json=json_insert(reviewed_instructions_json,'$[#]',?) WHERE id=? AND NOT EXISTS (SELECT 1 FROM json_each(reviewed_instructions_json) WHERE value=?)",
    input.expected_message_version,
    input.owner_instruction,
    id,
    input.owner_instruction,
  );
  return {
    content,
    target_device_id: r.target_device_id,
    target_local_bot_id: r.target_local_bot_id,
    target_team_bot_id: r.target_team_bot_id,
    expected_message_version: r.latest_message_version,
  };
}
export function receipt(out: Outbox, user: string, id: string, input: Receipt) {
  const r = owned(out.sql, user, id);
  target(r, input);
  if (
    (r.status === "delivered" || r.status === "returned") &&
    r.local_bot_message_id === input.local_bot_message_id &&
    r.delivered_prompt_text === input.delivered_prompt_text
  )
    return { status: r.status };
  pending(r);
  if (r.reviewed_message_version !== input.expected_message_version) fail("invalid_state");
  const instructions = JSON.parse(r.reviewed_instructions_json) as string[];
  const prompt = deliveryPrompt(out.sql, r);
  const instruction = instructions.find((value) => prompt(value) === input.delivered_prompt_text);
  if (instruction === undefined) fail("invalid_state");
  const now = new Date().toISOString();
  out.sql.exec(
    "UPDATE inbox_requests SET status='delivered',state_sync_seq=(SELECT sync_epoch FROM team_meta),reviewed_instructions_json='[]',owner_instruction=?,delivered_prompt_text=?,local_bot_message_id=?,delivered_at=?,updated_at=? WHERE id=?",
    instruction,
    input.delivered_prompt_text,
    input.local_bot_message_id,
    now,
    now,
    id,
  );
  out.request(id);
  return { status: "delivered" };
}
export function closeRequest(
  out: Outbox,
  id: string,
  reason: string,
  rejection: string | null = null,
) {
  const now = new Date().toISOString();
  out.sql.exec(
    "UPDATE inbox_requests SET status='dismissed',state_sync_seq=(SELECT sync_epoch FROM team_meta),reviewed_instructions_json='[]',close_reason=?,rejection_reason=?,updated_at=?,resolved_at=? WHERE id=?",
    reason,
    rejection,
    now,
    now,
    id,
  );
  out.request(id);
}
export function dismiss(out: Outbox, user: string, id: string, rejection: string | null) {
  pending(owned(out.sql, user, id));
  closeRequest(out, id, "rejected", rejection);
  return { status: "dismissed" };
}
export function publish(out: Outbox, input: ReturnInput) {
  const sql = out.sql,
    r = owned(sql, input.userId, input.requestId);
  channel(sql, r.channel_id);
  if (r.status === "returned")
    return sql
      .exec<{ id: string; seq: number }>(
        "SELECT id,seq FROM messages WHERE source_request_id=?",
        r.id,
      )
      .one();
  if (r.status !== "delivered") fail("invalid_state");
  if (containsSensitiveContent(input.body) && input.sensitiveOverrideAck !== true)
    fail("sensitive_content_detected");
  const msg = append(sql, input.userId, r.channel_id, input.body, [], r.target_team_bot_id, r.id);
  const now = new Date().toISOString();
  sql.exec(
    "UPDATE inbox_requests SET status='returned',state_sync_seq=(SELECT sync_epoch FROM team_meta),updated_at=?,resolved_at=? WHERE id=?",
    now,
    now,
    r.id,
  );
  out.request(r.id);
  return msg;
}
