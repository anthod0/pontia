import { json } from "@sveltejs/kit";
import { and, eq } from "drizzle-orm";
import { devices, teamBotBindings, teams } from "$lib/server/db/schema";
import { remoteDatabase } from "$lib/server/remote-access/http";
import { remoteCoworkPrincipal } from "$lib/server/remote-cowork";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = async (event) => {
  const deviceId = event.params.device_id;
  const principal = await remoteCoworkPrincipal(event, { deviceId, lastSeenIntervalMs: 300_000 });
  if (principal instanceof Response) return principal;
  const db = remoteDatabase(event);
  const [updates, bindings] = await db.batch([
    db
      .update(devices)
      .set({ lastHeartbeatAt: new Date().toISOString() })
      .where(and(eq(devices.id, deviceId), eq(devices.userId, principal.userId)))
      .returning({ id: devices.id }),
    db
      .select({ deviceId: teamBotBindings.deviceId })
      .from(teamBotBindings)
      .innerJoin(teams, eq(teams.id, teamBotBindings.teamId))
      .where(and(eq(teamBotBindings.deviceId, deviceId), eq(teams.status, "active")))
      .limit(1),
  ]);
  if (!updates.length) return json({ error: "not_found" }, { status: 404 });
  const active = bindings.length > 0;
  return json({ active, heartbeat_secs: active ? 60 : 300, lease_ttl_secs: 180 });
};
