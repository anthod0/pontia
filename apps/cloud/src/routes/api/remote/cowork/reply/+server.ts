import { isUuidV7 } from "$lib/server/uuid";
import { authenticatedReply } from "./route";
import type { RequestHandler } from "./$types";
export const POST: RequestHandler = (event) =>
  authenticatedReply(event, (service, userId, requestId, input) => {
    const ids = input.attachment_ids;
    if (
      ids !== undefined &&
      (!Array.isArray(ids) ||
        ids.length > 10 ||
        !ids.every((id) => typeof id === "string" && isUuidV7(id)))
    )
      return null;
    if (
      typeof input.body !== "string" ||
      input.body.length > 16000 ||
      (!input.body.trim() && !ids?.length)
    )
      return null;
    return service.publishReturn({
      userId,
      requestId,
      body: input.body,
      ...(ids && { attachmentIds: ids.map((id) => id.toLowerCase()) }),
    });
  });
