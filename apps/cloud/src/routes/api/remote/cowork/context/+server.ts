import { remoteCowork } from "$lib/server/remote-cowork";
import type { RequestHandler } from "./$types";
export const POST: RequestHandler = (event) =>
  remoteCowork(event, (service, userId, input) =>
    service.requestContext({
      userId,
      requestId: input.request_id,
      limit: input.limit,
      before: input.before,
    }),
  );
