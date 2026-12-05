import type { CoworkInternalRpc, RpcStatus } from "@pontia/cowork-contract/rpc";
import { isCoworkRegionBlocked } from "@pontia/cowork-contract/constants";
import { json, type RequestEvent } from "@sveltejs/kit";
import { and, eq } from "drizzle-orm";
import { devices } from "@pontia/cloud-db/schema";
import { cliPrincipal, remoteDatabase } from "./remote-access/http";

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

export async function remoteCoworkPrincipal(
  event: RequestEvent,
  options: { deviceId?: string; lastSeenIntervalMs?: number } = {},
) {
  const country = event.platform?.cf?.country ?? event.request.headers.get("cf-ipcountry");
  if (isCoworkRegionBlocked(country)) return new Response("Not Found", { status: 404 });
  const principal = await cliPrincipal(event, options.lastSeenIntervalMs);
  if (!principal) return json({ error: "invalid_credentials" }, { status: 401 });
  if (
    !(await event.platform!.env.REMOTE_COWORK_RATE_LIMIT.limit({ key: principal.userId })).success
  )
    return json({ error: "rate_limited" }, { status: 429 });
  if (options.deviceId !== undefined) {
    const device = await remoteDatabase(event)
      .select({ id: devices.id })
      .from(devices)
      .where(and(eq(devices.id, options.deviceId), eq(devices.userId, principal.userId)))
      .get();
    if (!device) return json({ error: "not_found" }, { status: 404 });
  }
  return principal;
}

export async function remoteCowork(
  event: RequestEvent,
  forward: (
    service: CoworkInternalRpc,
    userId: string,
    input: Record<string, unknown>,
  ) => Promise<RpcStatus> | null,
  options: { deviceId?: string; lastSeenIntervalMs?: number } = {},
) {
  const principal = await remoteCoworkPrincipal(event, options);
  if (principal instanceof Response) return principal;
  const input =
    event.request.method === "DELETE" ? {} : await event.request.json().catch(() => null);
  if (!isRecord(input)) return json({ error: "invalid_input" }, { status: 400 });
  try {
    const result = await forward(event.platform!.env.COWORK_SERVICE, principal.userId, input);
    if (!result) return json({ error: "invalid_input" }, { status: 400 });
    const { status, ...payload } = result;
    return json(payload, { status });
  } catch {
    return json({ error: "cowork_unavailable" }, { status: 503 });
  }
}
