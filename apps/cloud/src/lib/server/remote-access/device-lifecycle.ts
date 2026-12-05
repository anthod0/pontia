import { and, eq, ne } from "drizzle-orm";
import type { Database } from "@pontia/cloud-db";
import { devices, teamBotBindings, teams } from "@pontia/cloud-db/schema";
import { isUuidV7 } from "@pontia/cloud-auth";
import type { DeviceUnregistration } from "./registration";

export async function deleteUserDevice(
  db: Database,
  userId: string,
  deviceId: string,
  coworkService?: App.Platform["env"]["COWORK_SERVICE"],
): Promise<DeviceUnregistration & { notifiedTeamIds: string[] }> {
  if (!isUuidV7(deviceId)) return { status: "not_found", notifiedTeamIds: [] };

  const [targets, deleted] = await db.batch([
    db
      .selectDistinct({ teamId: teams.id, doObjectId: teams.doObjectId })
      .from(teamBotBindings)
      .innerJoin(teams, eq(teams.id, teamBotBindings.teamId))
      .where(
        and(
          eq(teamBotBindings.deviceId, deviceId),
          eq(teamBotBindings.ownerUserId, userId),
          eq(teams.status, "active"),
        ),
      ),
    db
      .delete(devices)
      .where(and(eq(devices.id, deviceId), eq(devices.userId, userId)))
      .returning({ id: devices.id }),
  ]);

  if (deleted.length === 0) {
    const otherDevice = await db
      .select({ id: devices.id })
      .from(devices)
      .where(and(eq(devices.id, deviceId), ne(devices.userId, userId)))
      .get();
    return { status: otherDevice ? "conflict" : "not_found", notifiedTeamIds: [] };
  }

  if (targets.length && coworkService) {
    try {
      const { failedTeamIds } = await coworkService.notifyTeamsDeviceRemoved({
        deviceId,
        userId,
        targets,
      });
      const failed = new Set(failedTeamIds);
      return {
        status: "deleted",
        notifiedTeamIds: targets.map(({ teamId }) => teamId).filter((id) => !failed.has(id)),
      };
    } catch (error) {
      console.warn("Failed to notify Cowork of device removal", { deviceId, error });
    }
  }
  return { status: "deleted", notifiedTeamIds: [] };
}
