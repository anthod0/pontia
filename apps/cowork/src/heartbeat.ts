import {
  ACTIVE_HEARTBEAT_SECONDS,
  IDLE_HEARTBEAT_SECONDS,
  HEARTBEAT_LEASE_SECONDS,
} from "@pontia/cowork-contract/constants";
import type { UserDevice } from "@pontia/cowork-contract/rpc";

export async function heartbeat(db: D1Database, { deviceId, userId }: UserDevice) {
  const [updated, bindings] = await db.batch<{ local_bot_id: string; active: number }>([
    db
      .prepare("UPDATE devices SET last_heartbeat_at=? WHERE id=? AND user_id=?")
      .bind(new Date().toISOString(), deviceId, userId),
    db
      .prepare(`SELECT b.local_bot_id, MAX(t.status='active') AS active FROM team_bot_bindings b
      JOIN teams t ON t.id=b.team_id WHERE b.device_id=? AND b.owner_user_id=? GROUP BY b.local_bot_id`)
      .bind(deviceId, userId),
  ]);
  if (!updated.meta.changes) return { status: 404, error: "not_found" };
  const active = bindings.results.some((b) => b.active);
  return {
    status: 200 as const,
    active,
    bound_local_bot_ids: bindings.results.map((b) => b.local_bot_id),
    heartbeat_secs: active ? ACTIVE_HEARTBEAT_SECONDS : IDLE_HEARTBEAT_SECONDS,
    lease_ttl_secs: HEARTBEAT_LEASE_SECONDS,
  };
}
