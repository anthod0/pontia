import { notifyTeamsDeviceRemoved, deviceOwnedByUser } from "./directory";
import type { Env } from "./types";

export async function retryDeviceUnbinds(env: Env) {
  const { results } = await env.DB.prepare(
    "SELECT device_id, user_id FROM cowork_device_unbind_queue",
  ).all<{ device_id: string; user_id: string }>();
  for (const { device_id: deviceId, user_id: userId } of results) {
    try {
      if (!(await deviceOwnedByUser(env.DB, deviceId, userId))) {
        const { failedTeamIds } = await notifyTeamsDeviceRemoved(env, { deviceId, userId });
        if (failedTeamIds.length) continue;
      }
      await env.DB.prepare("DELETE FROM cowork_device_unbind_queue WHERE device_id=? AND user_id=?")
        .bind(deviceId, userId)
        .run();
    } catch (error) {
      console.warn("Failed to retry device unbind", { deviceId, error });
    }
  }
}
