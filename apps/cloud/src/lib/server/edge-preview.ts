import { isValidEdgeHostname } from "@pontia/remote-access-core/edgeEndpoint";
import { json, type RequestEvent } from "@sveltejs/kit";
import { and, eq, isNotNull, ne, notExists } from "drizzle-orm";
import { environment } from "./auth/http";
import type { Database } from "@pontia/cloud-db";
import { edges } from "@pontia/cloud-db/schema";
import { edgeHost, resolvesToPublicAddresses, verifyEdgeOwnership } from "./edge-network";
import { bearerCredential, remoteDatabase } from "./remote-access/http";
import { authenticateEdgeCredential, parseEdgeCredential } from "./remote-access/resources";

export async function confirmEdgePreview(event: RequestEvent) {
  if (event.url.protocol !== "https:") return json({ error: "https_required" }, { status: 400 });
  const env = environment(event);
  const db = remoteDatabase(event);
  const credential = bearerCredential(event.request);
  const principal = credential && (await authenticateEdgeCredential(db, credential));
  if (!principal) return json({ error: "invalid_edge_credentials" }, { status: 401 });
  const edge = await db
    .select({ tunnelUrl: edges.tunnelUrl })
    .from(edges)
    .where(eq(edges.id, principal.edgeId))
    .get();
  if (!edge) return json({ error: "invalid_edge_credentials" }, { status: 401 });
  const input: unknown = await event.request.json().catch(() => null);
  if (
    !input ||
    typeof input !== "object" ||
    !("preview_base_hostname" in input) ||
    Object.keys(input).length !== 1
  )
    return json({ error: "invalid_confirmation" }, { status: 400 });
  return confirmCustomPreview(
    db,
    env,
    principal.edgeId,
    credential,
    edge.tunnelUrl,
    input.preview_base_hostname,
  );
}

export function isValidCustomPreviewBase(base: string, controlHost: string) {
  return (
    isValidEdgeHostname(controlHost) &&
    isValidEdgeHostname(base) &&
    isValidEdgeHostname(`65535-${"0".repeat(32)}.${base}`) &&
    base !== "pontia.run" &&
    base !== "pontia.dev" &&
    !base.endsWith(".pontia.dev") &&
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
    return json({ preview_base_hostname: null });
  }
  if (typeof base !== "string" || !isValidCustomPreviewBase(base, controlHost))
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
    return json({ preview_base_hostname: base });
  } catch {
    return json({ error: "service_unavailable" }, { status: 503 });
  }
}
