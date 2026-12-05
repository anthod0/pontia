import { asc, eq } from "drizzle-orm";
import type { Database } from "@pontia/cloud-db";
import { devices } from "@pontia/cloud-db/schema";

export type DashboardDevice = {
  deviceHandle: string;
  deviceId: string;
  edgeId: string;
  name: string;
};

export async function listDashboardDevices(
  db: Database,
  userId: string,
): Promise<DashboardDevice[]> {
  return db
    .select({
      deviceHandle: devices.handle,
      deviceId: devices.id,
      edgeId: devices.edgeId,
      name: devices.name,
    })
    .from(devices)
    .where(eq(devices.userId, userId))
    .orderBy(asc(devices.handle));
}
