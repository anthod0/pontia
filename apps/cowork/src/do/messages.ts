import { v7 } from "uuid";
import { fail } from "../types";
import type { MessageInput, Paging } from "../validation";
import type { Outbox } from "./outbox";

export function member(sql: SqlStorage, user: string) {
  const m = sql
    .exec<{ role: string; user_id: string; display_name: string | null }>(
      "SELECT user_id,role,display_name FROM team_members,team_meta WHERE user_id=? AND team_members.status='active' AND team_meta.status='active'",
      user,
    )
    .toArray()[0];
  return m ?? fail("forbidden");
}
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
  bot: string | null = null,
  request: string | null = null,
) {
  const id = v7(),
    now = new Date().toISOString();
  const { seq } = sql
    .exec<{ seq: number }>(
      "UPDATE channels SET last_message_seq=last_message_seq+1,last_message_id=?,last_message_at=? WHERE id=? RETURNING last_message_seq AS seq",
      id,
      now,
      cid,
    )
    .one();
  sql.exec(
    "INSERT INTO messages(id,channel_id,seq,created_epoch,kind,sender_user_id,body,mentions_json,sender_team_bot_id,source_request_id) VALUES(?,?,?,(SELECT sync_epoch FROM team_meta),?,?,?,?,?,?)",
    id,
    cid,
    seq,
    bot ? "bot_return" : "user",
    user,
    body,
    JSON.stringify(mentions),
    bot,
    request,
  );
  return { id, seq };
}
export function sendMessage(out: Outbox, user: string, cid: string, input: MessageInput) {
  const sql = out.sql,
    sender = member(sql, user);
  channel(sql, cid);
  const mentions = Array.from(new Set(input.mentions.map((m) => m.target_id)), (target_id) => ({
    target_kind: "team_bot" as const,
    target_id,
  }));
  const msg = append(sql, user, cid, input.body, mentions);
  const requests = [];
  for (const { target_id } of mentions) {
    const bot =
      sql
        .exec<{ owner_user_id: string; device_id: string; local_bot_id: string }>(
          "SELECT owner_user_id,device_id,local_bot_id FROM team_bots WHERE id=? AND is_team_member=1",
          target_id,
        )
        .toArray()[0] ?? fail("invalid_input");
    const id = v7();
    sql.exec(
      "INSERT INTO message_mentions VALUES(?,?,?,'team_bot',?)",
      msg.id,
      cid,
      msg.seq,
      target_id,
    );
    sql.exec(
      `INSERT INTO inbox_requests(id,channel_id,source_message_id,sender_user_id,sender_role_snapshot,original_team_bot_id,target_team_bot_id,owner_user_id,target_device_id,target_local_bot_id,snapshot_body,is_self_trigger,expires_at)
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)`,
      id,
      cid,
      msg.id,
      user,
      sender.role,
      target_id,
      target_id,
      bot.owner_user_id,
      bot.device_id,
      bot.local_bot_id,
      input.body,
      Number(bot.owner_user_id === user),
      new Date(Date.now() + 7 * 86400000).toISOString(),
    );
    out.request(id);
    requests.push({
      request_id: id,
      target_team_bot_id: target_id,
      status: "pending",
      latest_message_version: 1,
    });
  }
  return { ...msg, requests };
}
export function listMessages(sql: SqlStorage, user: string, cid: string, p: Paging) {
  member(sql, user);
  channel(sql, cid);
  const after = p.after_seq !== undefined;
  const rows = sql
    .exec<{
      id: string;
      seq: number;
      mentions_json: string;
      body: string;
      kind: string;
      sender_user_id: string;
      sender_team_bot_id: string | null;
      source_request_id: string | null;
      created_at: string;
      edit_version: number;
    }>(
      `SELECT id,seq,mentions_json,body,kind,sender_user_id,sender_team_bot_id,source_request_id,created_at,edit_version FROM messages WHERE channel_id=? AND seq ${after ? ">" : "<"} ? ORDER BY seq ${after ? "ASC" : "DESC"} LIMIT ?`,
      cid,
      p.after_seq ?? p.cursor ?? Number.MAX_SAFE_INTEGER,
      p.limit,
    )
    .toArray();
  if (!after) rows.reverse();
  const cardColumns =
    "r.source_message_id,r.id AS request_id,r.target_team_bot_id,r.status,r.latest_message_version,r.close_reason";
  type Card = {
    source_message_id: string;
    request_id: string;
    target_team_bot_id: string;
    status: string;
    latest_message_version: number;
    close_reason: string | null;
  };
  const cards = sql
    .exec<Card>(
      `SELECT ${cardColumns} FROM inbox_requests r WHERE source_message_id IN (SELECT value FROM json_each(?))`,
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
    messages: rows.map(({ mentions_json, ...m }) => ({
      ...m,
      mentions: JSON.parse(mentions_json) as MessageInput["mentions"],
      requests: cards.filter((card) => card.source_message_id === m.id),
    })),
  };
}
