import { MAX_ATTACHMENTS, MAX_MESSAGE_LENGTH } from "@pontia/cowork-contract/constants";
import { isUuidV7 } from "@pontia/cloud-auth";
import { authenticatedReply } from "./route";
import type { RequestHandler } from "./$types";
export const POST: RequestHandler = (event) =>
  authenticatedReply(event, (service, userId, requestId, input) => {
    const ids = input.attachment_ids;
    if (
      ids !== undefined &&
      (!Array.isArray(ids) ||
        ids.length > MAX_ATTACHMENTS ||
        !ids.every((id) => typeof id === "string" && isUuidV7(id)))
    )
      return null;
    if (
      typeof input.body !== "string" ||
      input.body.length > MAX_MESSAGE_LENGTH ||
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
