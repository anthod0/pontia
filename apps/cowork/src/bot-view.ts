import type { BotWorkStatus } from "./types";

type BoundBot = {
  owner_user_id: string;
  device_id: string;
  local_bot_id: string;
  work_status: BotWorkStatus;
};

// Matches lease_ttl_secs returned by the device heartbeat endpoint.
const heartbeatLeaseMs = 180_000;

export async function botView(db: D1Database, userId: string, bots: (BoundBot | null)[]) {
  const deviceIds = new Set(bots.flatMap((bot) => (bot ? [bot.device_id] : [])));
  const active = new Set<string>();
  if (deviceIds.size) {
    const { results } = await db
      .prepare(
        "SELECT id,last_heartbeat_at FROM devices WHERE id IN (SELECT value FROM json_each(?))",
      )
      .bind(JSON.stringify([...deviceIds]))
      .all<{ id: string; last_heartbeat_at: string | null }>();
    const cutoff = Date.now() - heartbeatLeaseMs;
    for (const { id, last_heartbeat_at } of results) {
      if (last_heartbeat_at && Date.parse(last_heartbeat_at) >= cutoff) active.add(id);
    }
  }
  return <T extends BoundBot>(bot: T) => ({
    ...bot,
    device_id: bot.owner_user_id === userId ? bot.device_id : null,
    local_bot_id: bot.owner_user_id === userId ? bot.local_bot_id : null,
    work_status: active.has(bot.device_id) ? bot.work_status : ("offline" as const),
  });
}
