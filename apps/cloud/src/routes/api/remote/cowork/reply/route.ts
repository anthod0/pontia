import type { RequestEvent } from "@sveltejs/kit";
import { remoteCowork } from "$lib/server/remote-cowork";
import { isUuidV7 } from "$lib/server/uuid";

type Service = App.Platform["env"]["COWORK_SERVICE"];
export async function authenticatedReply(
  event: RequestEvent,
  forward: (
    service: Service,
    userId: string,
    requestId: string,
    input: Record<string, unknown>,
  ) => Promise<{ status: number }> | null,
) {
  return remoteCowork(event, (service, userId, input) =>
    typeof input.request_id === "string" && isUuidV7(input.request_id)
      ? forward(service, userId, input.request_id.toLowerCase(), input)
      : null,
  );
}
