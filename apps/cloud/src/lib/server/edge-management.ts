import { and, eq, inArray } from "drizzle-orm";
import type { Database } from "@pontia/cloud-db";
import { devices, edges, edgeTickets } from "@pontia/cloud-db/schema";

export async function removeOwnedEdge(db: Database, userId: string, edgeId: string) {
  const ownedPrivateEdge = and(
    eq(edges.id, edgeId),
    eq(edges.userId, userId),
    eq(edges.accessScope, "private"),
  );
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
