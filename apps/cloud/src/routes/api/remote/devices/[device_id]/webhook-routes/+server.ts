import { isUuidV7, sha256Base64url } from "@pontia/cloud-auth";
import { webhookRoutes } from "@pontia/cloud-db/schema";
import { json } from "@sveltejs/kit";
import { and, eq } from "drizzle-orm";
import { base64url } from "jose";
import { recordWebhookRouteAttempt } from "$lib/server/auth/device";
import { cliPrincipal, remoteDatabase } from "$lib/server/remote-access/http";
import { findOwnedDeviceTarget } from "$lib/server/remote-access/resources";
import type { RequestHandler } from "./$types";

function response(status: number, body: Record<string, string>) {
  return json(body, { status, headers: { "Cache-Control": "no-store" } });
}

export const POST: RequestHandler = async (event) => {
  try {
    const principal = await cliPrincipal(event);
    if (!principal) return response(401, { error: "invalid_credentials" });
    const body = await event.request.json().catch(() => null);
    if (!body || typeof body !== "object" || !("hook_id" in body) || !("action" in body))
      return response(400, { error: "invalid_request" });
    const hookId = body.hook_id;
    if (typeof hookId !== "string" || !isUuidV7(hookId) || hookId !== hookId.toLowerCase())
      return response(400, { error: "invalid_request" });

    const db = remoteDatabase(event);
    const target = await findOwnedDeviceTarget(db, principal.userId, event.params.device_id);
    if (!target) return response(404, { error: "device_not_found" });
    const deviceId = target.deviceId;
    if (body.action === "delete") {
      await db
        .delete(webhookRoutes)
        .where(and(eq(webhookRoutes.deviceId, deviceId), eq(webhookRoutes.hookId, hookId)));
      return response(200, {});
    }
    if (body.action !== "create") return response(400, { error: "invalid_request" });
    if (!(await recordWebhookRouteAttempt(db, deviceId)))
      return response(429, { error: "rate_limited" });

    const token = base64url.encode(crypto.getRandomValues(new Uint8Array(32)));
    await db
      .insert(webhookRoutes)
      .values({ deviceId, hookId, tokenHash: await sha256Base64url(token) });
    return response(200, { hook_url: new URL("/api/hooks/" + token, event.request.url).href });
  } catch {
    return response(503, { error: "service_unavailable" });
  }
};
