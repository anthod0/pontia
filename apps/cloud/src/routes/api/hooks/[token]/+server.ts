import { sha256Base64url } from "@pontia/cloud-auth";
import { webhookRoutes, devices, edges } from "@pontia/cloud-db/schema";
import { and, eq, or } from "drizzle-orm";
import { environment } from "$lib/server/auth/http";
import { capabilitySigningKey, signWebhookToken } from "$lib/server/edge-auth";
import { edgeApiOrigin } from "$lib/server/edge-network";
import { remoteDatabase } from "$lib/server/remote-access/http";
import type { RequestHandler } from "./$types";

// Match the tunnel's webhook allowlist. Never forward browser credentials.
const webhookHeaders = [
  "content-type",
  "content-encoding",
  "x-hub-signature-256",
  "x-github-event",
  "x-github-delivery",
  "x-gitlab-event",
  "x-gitlab-event-uuid",
  "x-webhook-signature-256",
  "x-webhook-event",
  "x-webhook-delivery",
  "stripe-signature",
  "x-slack-signature",
  "x-slack-request-timestamp",
  "webhook-id",
  "webhook-signature",
  "webhook-timestamp",
];

export const POST: RequestHandler = async (event) => {
  try {
    const hash = await sha256Base64url(event.params.token);
    const route = await remoteDatabase(event)
      .select({
        hookId: webhookRoutes.hookId,
        deviceId: devices.id,
        edgeId: edges.id,
        tunnelUrl: edges.tunnelUrl,
      })
      .from(webhookRoutes)
      .innerJoin(devices, eq(devices.id, webhookRoutes.deviceId))
      .innerJoin(edges, eq(edges.id, devices.edgeId))
      .where(
        and(
          eq(webhookRoutes.tokenHash, hash),
          or(eq(edges.accessScope, "public"), eq(edges.userId, devices.userId)),
        ),
      )
      .get();
    if (!route) return new Response(null, { status: 404 });
    const origin = edgeApiOrigin(route.tunnelUrl);
    if (!origin) return new Response(null, { status: 503 });

    const key = await capabilitySigningKey(environment(event).E2E_CAPABILITY_SIGNING_KEY);
    const token = await signWebhookToken(key, route);
    const headers = new Headers({ authorization: "Bearer " + token });
    for (const name of webhookHeaders) {
      const value = event.request.headers.get(name);
      if (value !== null) headers.set(name, value);
    }
    const response = await event.fetch(origin + "/hooks", {
      method: "POST",
      headers,
      body: event.request.body,
      credentials: "omit",
      redirect: "manual",
    });
    return new Response(null, {
      status: response.status >= 300 && response.status < 400 ? 502 : response.status,
    });
  } catch {
    return new Response(null, { status: 503 });
  }
};
