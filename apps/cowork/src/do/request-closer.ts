import type { Outbox } from "./outbox";

function closeMatching(
  out: Outbox,
  whereSql: string,
  params: SqlStorageValue[],
  reason: string,
  rejection: string | null,
  status: "pending" | "delivered",
) {
  return out.transaction(() => {
    const now = new Date().toISOString();
    const closed = out.sql
      .exec<{ id: string; owner_user_id: string }>(
        `UPDATE inbox_requests SET status='dismissed', close_reason=?, rejection_reason=?,
       state_sync_seq=(SELECT sync_epoch FROM team_meta), reviewed_instructions_json='[]',
       resolved_at=?, updated_at=? WHERE status=? AND (${whereSql}) RETURNING id,owner_user_id`,
        reason,
        rejection,
        now,
        now,
        status,
        ...params,
      )
      .toArray();
    for (const { id } of closed) out.request(id);
    return closed;
  });
}

export function closeRequest(
  out: Outbox,
  id: string,
  reason: string,
  rejection: string | null = null,
) {
  return closeMatching(out, "id=?", [id], reason, rejection, "pending");
}

export function closePendingWhere(
  out: Outbox,
  whereSql: string,
  params: SqlStorageValue[],
  reason: string,
) {
  return closeMatching(out, whereSql, params, reason, null, "pending");
}

export function closeDeliveredOwnerRequests(out: Outbox, userId: string) {
  return closeMatching(out, "owner_user_id=?", [userId], "owner_left", null, "delivered");
}
