import { json } from "@sveltejs/kit";
import { cliPrincipal } from "$lib/server/remote-access/http";
import { isUuidV7 } from "$lib/server/uuid";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = async (event) => {
  const principal = await cliPrincipal(event);
  if (!principal) return json({ error: "invalid_credentials" }, { status: 401 });

  const input: unknown = await event.request.json().catch(() => null);
  if (
    !input ||
    typeof input !== "object" ||
    !("request_id" in input) ||
    !("body" in input) ||
    typeof input.request_id !== "string" ||
    !isUuidV7(input.request_id) ||
    typeof input.body !== "string" ||
    !input.body.trim() ||
    input.body.length > 16000 ||
    ("sensitive_override_ack" in input && typeof input.sensitive_override_ack !== "boolean")
  ) {
    return json({ error: "invalid_input" }, { status: 400 });
  }

  const service = event.platform!.env.COWORK_SERVICE;
  let result;
  try {
    result = await service.publishReturn({
      userId: principal.userId,
      requestId: input.request_id.toLowerCase(),
      body: input.body,
      sensitiveOverrideAck:
        "sensitive_override_ack" in input && input.sensitive_override_ack === true,
    });
  } catch {
    return json({ error: "cowork_unavailable" }, { status: 503 });
  }

  if (result.status === 422) {
    return json({ error: result.error, findings: result.findings ?? [] }, { status: 422 });
  }
  const { status, ...payload } = result;
  return json(payload, { status });
};
