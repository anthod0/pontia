import type { RequestEvent } from "@sveltejs/kit";
import { remoteCowork } from "$lib/server/remote-cowork";

type Service = App.Platform["env"]["COWORK_SERVICE"];
type Bot = Parameters<Service["deleteDeviceBot"]>[0];
export function deviceBot(
  event: RequestEvent<{ device_id: string; local_bot_id: string }>,
  forward: (
    service: Service,
    bot: Bot,
    input: Record<string, unknown>,
  ) => Promise<{ status: number }> | null,
) {
  const { device_id: deviceId, local_bot_id: localBotId } = event.params;
  return remoteCowork(
    event,
    (service, userId, input) =>
      localBotId.trim() && localBotId.length <= 128
        ? forward(service, { userId, deviceId, localBotId }, input)
        : null,
    { deviceId, lastSeenIntervalMs: 60000 },
  );
}
