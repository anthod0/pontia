import { and, eq, ne } from "drizzle-orm";
import type { Database } from "@pontia/cloud-db";
import { devices } from "@pontia/cloud-db/schema";
import { isUuidV7 } from "@pontia/cloud-auth";
import type { DeviceUnregistration } from "./registration";

export async function deleteUserDevice(
  db: Database,
  userId: string,
  deviceId: string,
): Promise<DeviceUnregistration> {
  if (!isUuidV7(deviceId)) return { status: "not_found" };

  const ownedDevice = and(eq(devices.id, deviceId), eq(devices.userId, userId));
  const deleted = await db.delete(devices).where(ownedDevice).returning({ id: devices.id });
  if (deleted.length === 0) {
    const otherDevice = await db
      .select({ id: devices.id })
      .from(devices)
      .where(and(eq(devices.id, deviceId), ne(devices.userId, userId)))
      .get();
    return { status: otherDevice ? "conflict" : "not_found" };
  }

  return { status: "deleted" };
}
