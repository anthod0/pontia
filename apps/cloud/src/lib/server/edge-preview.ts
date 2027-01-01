import { isValidEdgeHostname } from "@pontia/remote-access-core/edgeEndpoint";
import { json, type RequestEvent } from "@sveltejs/kit";
import { and, eq, isNotNull, ne, notExists } from "drizzle-orm";
import { environment } from "./auth/http";
import type { Database } from "@pontia/cloud-db";
import { edges } from "@pontia/cloud-db/schema";
import {
  edgeHost,
  resolvesToPublicAddresses,
  verifyEdgeOwnership,
  previewIpv4,
  isLegacyEdgeDnsOwner,
  isOfficialPreviewEdge,
  previewBase,
  previewDns,
  probePreview,
} from "./edge-network";
import { bearerCredential, remoteDatabase } from "./remote-access/http";
import { authenticateEdgeCredential, parseEdgeCredential } from "./remote-access/resources";

export async function manageEdgePreview(event: RequestEvent, operation: "provision" | "confirm") {
  if (event.url.protocol !== "https:") return json({ error: "https_required" }, { status: 400 });
  const env = environment(event);
  const db = remoteDatabase(event);
  const credential = bearerCredential(event.request);
  const principal = credential && (await authenticateEdgeCredential(db, credential));
  if (!principal) return json({ error: "invalid_edge_credentials" }, { status: 401 });
  const edge = await db
    .select({ userId: edges.userId, tunnelUrl: edges.tunnelUrl, previewLabel: edges.previewLabel })
    .from(edges)
    .where(eq(edges.id, principal.edgeId))
    .get();
  if (!edge) return json({ error: "invalid_edge_credentials" }, { status: 401 });
  const official = isOfficialPreviewEdge(env, principal.edgeId);
  if (operation === "confirm") {
    const body = await event.request.text();
    let input: unknown;
    try {
      input = body === "" ? {} : JSON.parse(body);
    } catch {
      return json({ error: "invalid_confirmation" }, { status: 400 });
    }
    if (!input || typeof input !== "object" || Array.isArray(input))
      return json({ error: "invalid_confirmation" }, { status: 400 });
    if (Object.keys(input).length > 0) {
      if (official) return json({ error: "invalid_confirmation" }, { status: 400 });
      const base = "preview_base_hostname" in input ? input.preview_base_hostname : undefined;
      if (Object.keys(input).length !== 1)
        return json({ error: "invalid_confirmation" }, { status: 400 });
      return confirmCustomPreview(db, env, principal.edgeId, credential, edge.tunnelUrl, base);
    }
  }
  if (!official && !isLegacyEdgeDnsOwner(env, edge.userId)) {
    return json({ error: "forbidden" }, { status: 403 });
  }
  if (!official && !env.PREVIEW_ZONE)
    return json({ error: "edge_preview_unavailable" }, { status: 409 });
  const base = official ? "pontia.run" : previewBase(edge.previewLabel, env.PREVIEW_ZONE);
  if (!base) return json({ error: "invalid_edge" }, { status: 409 });
  if (!(await env.EDGE_DNS_RATE_LIMIT.limit({ key: principal.edgeId })).success)
    return json({ error: "rate_limited" }, { status: 429 });
  try {
    if (operation === "confirm") {
      if (!(await probePreview(base, edge.tunnelUrl)))
        return json({ error: "preview_unreachable" }, { status: 422 });
      await db
        .update(edges)
        .set({ previewEnabled: 1, previewBaseHostname: null })
        .where(eq(edges.id, principal.edgeId));
    } else if (!official) {
      await previewDns(env).ensureA(`*.${base}`, await previewIpv4(edge.tunnelUrl, env));
    }
    return json({ preview_base_hostname: base, manage_certificate: !official });
  } catch {
    return json({ error: "service_unavailable" }, { status: 503 });
  }
}

export function isValidCustomPreviewBase(base: string, controlHost: string, previewZone?: string) {
  return (
    isValidEdgeHostname(controlHost) &&
    isValidEdgeHostname(base) &&
    isValidEdgeHostname(`65535-${"0".repeat(32)}.${base}`) &&
    !["pontia.dev", "pontia.run", previewZone].some(
      (zone) => zone && (base === zone || base.endsWith(`.${zone}`)),
    ) &&
    controlHost.slice(controlHost.indexOf(".") + 1) !== base
  );
}

async function confirmCustomPreview(
  db: Database,
  env: App.Platform["env"],
  edgeId: string,
  credential: string,
  tunnelUrl: string,
  base: unknown,
) {
  const controlHost = edgeHost(tunnelUrl);
  if (!controlHost || !isValidEdgeHostname(controlHost))
    return json({ error: "invalid_edge" }, { status: 409 });
  if (base === null) {
    await db
      .update(edges)
      .set({ previewEnabled: 0, previewBaseHostname: null })
      .where(and(eq(edges.id, edgeId), isNotNull(edges.previewBaseHostname)));
    return json({ preview_base_hostname: null, manage_certificate: false });
  }
  if (typeof base !== "string" || !isValidCustomPreviewBase(base, controlHost, env.PREVIEW_ZONE))
    return json({ error: "invalid_preview_hostname" }, { status: 400 });
  if (!(await env.EDGE_DNS_RATE_LIMIT.limit({ key: edgeId })).success)
    return json({ error: "rate_limited" }, { status: 429 });
  const otherOwner = db
    .select({ id: edges.id })
    .from(edges)
    .where(and(eq(edges.previewBaseHostname, base), ne(edges.id, edgeId)));
  try {
    if (await otherOwner.get())
      return json({ error: "hostname_already_registered" }, { status: 409 });
    const hostname = `probe.${base}`;
    const results = await Promise.all(
      [hostname, `${crypto.randomUUID()}.${base}`].map((name) =>
        resolvesToPublicAddresses(name, fetch),
      ),
    );
    if (results.includes("non_public")) return json({ error: "non_public_ip" }, { status: 422 });
    const port = Number(new URL(tunnelUrl).port || 443);
    if (
      !(await verifyEdgeOwnership(
        {
          edgeId,
          credentialSecret: parseEdgeCredential(credential)!.secret,
          hostname,
          port,
        },
        env.E2E_CAPABILITY_SIGNING_KEY,
        fetch,
      ))
    )
      return json({ error: "ownership_verification_failed" }, { status: 422 });
    const updated = await db
      .update(edges)
      .set({ previewBaseHostname: base, previewEnabled: 1 })
      .where(and(eq(edges.id, edgeId), notExists(otherOwner)))
      .returning({ id: edges.id })
      .get();
    if (!updated) return json({ error: "hostname_already_registered" }, { status: 409 });
    return json({ preview_base_hostname: base, manage_certificate: false });
  } catch {
    return json({ error: "service_unavailable" }, { status: 503 });
  }
}
