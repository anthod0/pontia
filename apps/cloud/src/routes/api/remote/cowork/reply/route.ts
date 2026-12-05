import type { CoworkInternalRpc, RpcStatus } from "@pontia/cowork-contract/rpc";
import type { RequestEvent } from "@sveltejs/kit";
import { remoteCowork } from "$lib/server/remote-cowork";
import { isUuidV7 } from "@pontia/cloud-auth";

export async function authenticatedReply(
  event: RequestEvent,
  forward: (
    service: CoworkInternalRpc,
    userId: string,
    requestId: string,
    input: Record<string, unknown>,
  ) => Promise<RpcStatus> | null,
) {
  return remoteCowork(event, (service, userId, input) =>
    typeof input.request_id === "string" && isUuidV7(input.request_id)
      ? forward(service, userId, input.request_id.toLowerCase(), input)
      : null,
  );
}
