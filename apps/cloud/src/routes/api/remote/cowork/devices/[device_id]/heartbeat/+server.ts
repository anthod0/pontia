import { remoteCowork } from "$lib/server/remote-cowork";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = (event) => {
  const deviceId = event.params.device_id;
  return remoteCowork(event, (service, userId) => service.heartbeat({ deviceId, userId }), {
    deviceId,
    lastSeenIntervalMs: 300_000,
    bodyless: true,
  });
};
