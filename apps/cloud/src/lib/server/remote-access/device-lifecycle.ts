import { and, eq, ne } from "drizzle-orm";
import type { Database } from "@pontia/cloud-db";
import { coworkDeviceUnbindQueue, devices } from "@pontia/cloud-db/schema";
import { isUuidV7 } from "@pontia/cloud-auth";
import type { DeviceUnregistration } from "./registration";

export async function deleteUserDevice(
  db: Database,
  userId: string,
  deviceId: string,
  coworkService?: App.Platform["env"]["COWORK_SERVICE"],
): Promise<DeviceUnregistration> {
  if (!isUuidV7(deviceId)) return { status: "not_found" };

  const ownedDevice = and(eq(devices.id, deviceId), eq(devices.userId, userId));
  const [, deleted] = await db.batch([
    db
      .insert(coworkDeviceUnbindQueue)
      .select(
        db
          .select({ deviceId: devices.id, userId: devices.userId })
          .from(devices)
          .where(ownedDevice),
      )
      .onConflictDoNothing(),
    db.delete(devices).where(ownedDevice).returning({ id: devices.id }),
  ]);
  if (deleted.length === 0) {
    const otherDevice = await db
      .select({ id: devices.id })
      .from(devices)
      .where(and(eq(devices.id, deviceId), ne(devices.userId, userId)))
      .get();
    return { status: otherDevice ? "conflict" : "not_found" };
  }

  if (coworkService) {
    try {
      const { failedTeamIds } = await coworkService.notifyTeamsDeviceRemoved({ deviceId, userId });
      if (!failedTeamIds.length) {
        await db
          .delete(coworkDeviceUnbindQueue)
          .where(
            and(
              eq(coworkDeviceUnbindQueue.deviceId, deviceId),
              eq(coworkDeviceUnbindQueue.userId, userId),
            ),
          );
      }
    } catch (error) {
      console.warn("Failed to notify Cowork of device removal", { deviceId, error });
    }
  }
  return { status: "deleted" };
}
