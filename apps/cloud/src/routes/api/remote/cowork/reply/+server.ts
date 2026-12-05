import { remoteCowork } from "$lib/server/remote-cowork";
import type { RequestHandler } from "./$types";
export const POST: RequestHandler = (event) =>
  remoteCowork(event, (service, userId, input) =>
    service.publishReturn({
      userId,
      requestId: input.request_id,
      body: input.body,
      attachmentIds: input.attachment_ids,
    }),
  );
