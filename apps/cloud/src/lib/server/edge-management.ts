import { and, eq, inArray } from "drizzle-orm";
import type { Database } from "@pontia/cloud-db";
import { devices, edges, edgeTickets } from "@pontia/cloud-db/schema";
import { managedEdgeDns } from "./edge-network";

export type EdgeDnsCleanup = {
  cleanupHostname(hostname: string | null, label: string | null): Promise<void>;
};

export async function removeOwnedEdge(
  db: Database,
  userId: string,
  edgeId: string,
  dns: EdgeDnsCleanup,
  managesDns: boolean,
) {
  const ownedPrivateEdge = and(
    eq(edges.id, edgeId),
    eq(edges.userId, userId),
    eq(edges.accessScope, "private"),
  );
  const edge = await db
    .select({ tunnelUrl: edges.tunnelUrl, previewLabel: edges.previewLabel })
    .from(edges)
    .where(ownedPrivateEdge)
    .get();
  if (!edge) return { status: "not_found" as const };
  if (managesDns) {
    const managedDns = managedEdgeDns(edge.tunnelUrl);
    if (managedDns || edge.previewLabel) {
      // Keep the database registration available for a retry when external DNS cleanup fails.
      await dns.cleanupHostname(managedDns?.hostname ?? null, edge.previewLabel);
    }
  }
  const removableId = db.select({ id: edges.id }).from(edges).where(ownedPrivateEdge);
  const [, , removed] = await db.batch([
    db.delete(devices).where(inArray(devices.edgeId, removableId)).returning({ id: devices.id }),
    db
      .delete(edgeTickets)
      .where(and(inArray(edgeTickets.expectedEdgeId, removableId), eq(edgeTickets.userId, userId)))
      .returning({ id: edgeTickets.id }),
    db.delete(edges).where(ownedPrivateEdge).returning({ id: edges.id }),
  ]);
  return { status: removed.length === 1 ? ("deleted" as const) : ("not_found" as const) };
}
