import { MAX_ATTACHMENTS } from "@pontia/cowork-contract/constants";
import { authenticatedReply } from "../route";
import type { RequestHandler } from "./$types";
export const POST: RequestHandler = (event) =>
  authenticatedReply(event, (service, userId, requestId, input) => {
    if (!Array.isArray(input.files) || !input.files.length || input.files.length > MAX_ATTACHMENTS)
      return null;
    return service.createReturnUploadGrants({ userId, requestId, files: input.files });
  });
