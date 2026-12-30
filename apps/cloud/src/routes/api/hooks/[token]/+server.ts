import { sha256Base64url } from "@pontia/cloud-auth";
import { webhookRoutes, devices, edges } from "@pontia/cloud-db/schema";
import { and, eq, or } from "drizzle-orm";
import { environment } from "$lib/server/auth/http";
import { capabilitySigningKey, signWebhookToken } from "$lib/server/edge-auth";
import { edgeApiOrigin } from "$lib/server/edge-network";
import { remoteDatabase } from "$lib/server/remote-access/http";
import type { RequestHandler } from "./$types";

// Keep the forwarding policy in sync with pontia-tunnel.
const blocked = new Set([
  "connection",
  "keep-alive",
  "proxy-connection",
  "proxy-authenticate",
  "proxy-authorization",
  "te",
  "trailer",
  "trailers",
  "transfer-encoding",
  "upgrade",
  "http2-settings",
  "content-length",
  "expect",
  "cookie",
  "cookie2",
  "set-cookie",
  "host",
  "forwarded",
  "x-real-ip",
  "true-client-ip",
  "via",
  "origin",
  "referer",
  "x-api-key",
  "api-key",
  "x-auth-token",
  "x-access-token",
  "x-webhook-secret",
  "x-gitlab-token",
  "x-original-url",
  "x-rewrite-url",
]);
const blockedPrefixes = ["x-forwarded-", "cf-", "x-pontia-", "sec-", "x-auth-request-"];

function webhookHeaders(input: Headers) {
  const connection = new Set(
    input
      .get("connection")
      ?.toLowerCase()
      .split(",")
      .map((name) => name.trim()),
  );
  const headers = new Headers();
  let count = 0;
  let bytes = 0;
  for (const [name, value] of input) {
    if (
      blocked.has(name) ||
      connection.has(name) ||
      blockedPrefixes.some((prefix) => name.startsWith(prefix))
    )
      continue;
    // Fetch header names and values are byte strings.
    bytes += name.length + value.length + 32;
    if (++count > 64 || value.length > 8192 || bytes > 32 * 1024) return null;
    // Authorization carries the routing JWT on the Cloud-to-edge hop.
    headers.set(name === "authorization" ? "x-pontia-webhook-authorization" : name, value);
  }
  return headers;
}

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
    const headers = webhookHeaders(event.request.headers);
    if (!headers) return new Response(null, { status: 431 });
    headers.set("authorization", "Bearer " + token);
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
