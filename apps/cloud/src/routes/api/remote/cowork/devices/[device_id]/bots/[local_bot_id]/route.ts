import type { CoworkInternalRpc, DeviceBot, RpcStatus } from "@pontia/cowork-contract/rpc";
import type { RequestEvent } from "@sveltejs/kit";
import { remoteCowork } from "$lib/server/remote-cowork";

export function deviceBot(
  event: RequestEvent<{ device_id: string; local_bot_id: string }>,
  forward: (
    service: CoworkInternalRpc,
    bot: DeviceBot,
    input: Record<string, unknown>,
  ) => Promise<RpcStatus> | null,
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
