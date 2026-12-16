import { isUuidV7 } from "@pontia/cloud-auth";
import { json } from "@sveltejs/kit";
import { recordWebhookTokenAttempt } from "$lib/server/auth/device";
import { environment } from "$lib/server/auth/http";
import { capabilitySigningKey, signWebhookToken } from "$lib/server/edge-auth";
import { edgeApiOrigin } from "$lib/server/edge-network";
import { cliPrincipal, remoteDatabase } from "$lib/server/remote-access/http";
import { findOwnedDeviceTarget } from "$lib/server/remote-access/resources";
import type { RequestHandler } from "./$types";

const MAX_TTL_SECONDS = 365 * 24 * 3600;

function response(status: number, body: Record<string, string>) {
  return json(body, { status, headers: { "Cache-Control": "no-store" } });
}

export const POST: RequestHandler = async (event) => {
  try {
    const principal = await cliPrincipal(event);
    if (!principal) return response(401, { error: "invalid_credentials" });

    const body: unknown = await event.request.json().catch(() => null);
    if (!body || typeof body !== "object" || !("hook_id" in body))
      return response(400, { error: "invalid_request" });
    const hookId = body.hook_id;
    const ttl = "ttl_sec" in body ? body.ttl_sec : MAX_TTL_SECONDS;
    if (
      typeof hookId !== "string" ||
      !isUuidV7(hookId) ||
      hookId !== hookId.toLowerCase() ||
      typeof ttl !== "number" ||
      !Number.isInteger(ttl)
    )
      return response(400, { error: "invalid_request" });

    const db = remoteDatabase(event);
    const target = await findOwnedDeviceTarget(db, principal.userId, event.params.device_id);
    if (!target) return response(404, { error: "device_not_found" });
    const origin = edgeApiOrigin(target.tunnelUrl);
    if (!origin) return response(409, { error: "edge_unavailable" });
    if (!(await recordWebhookTokenAttempt(db, target.deviceId)))
      return response(429, { error: "rate_limited" });

    const key = await capabilitySigningKey(environment(event).E2E_CAPABILITY_SIGNING_KEY);
    const expiresAt =
      Math.floor(Date.now() / 1000) + Math.min(MAX_TTL_SECONDS, Math.max(3600, ttl));
    const token = await signWebhookToken(key, {
      edgeId: target.edgeId,
      deviceId: target.deviceId,
      hookId,
      expiresAt,
    });
    return response(200, {
      token,
      edge_id: target.edgeId,
      edge_origin: origin,
      hook_url: `${origin}/hooks/${token}`,
      bearer_url: `${origin}/hooks`,
      expires_at: new Date(expiresAt * 1000).toISOString(),
    });
  } catch {
    return response(503, { error: "service_unavailable" });
  }
};
