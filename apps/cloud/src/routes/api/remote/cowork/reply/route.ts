import { json, type RequestEvent } from "@sveltejs/kit";
import { cliPrincipal } from "$lib/server/remote-access/http";
import { isUuidV7 } from "$lib/server/uuid";

type Service = App.Platform["env"]["COWORK_SERVICE"];
function isRecord(input: unknown): input is Record<string, unknown> {
  return !!input && typeof input === "object" && !Array.isArray(input);
}
export async function authenticatedReply(
  event: RequestEvent,
  forward: (
    service: Service,
    userId: string,
    requestId: string,
    input: Record<string, unknown>,
  ) => Promise<{ status: number }> | null,
) {
  const country = event.platform?.cf?.country ?? event.request.headers.get("cf-ipcountry");
  if (country?.toUpperCase() === "CN") return new Response("Not Found", { status: 404 });
  const principal = await cliPrincipal(event);
  if (!principal) return json({ error: "invalid_credentials" }, { status: 401 });
  const input = await event.request.json().catch(() => null);
  if (!isRecord(input) || typeof input.request_id !== "string" || !isUuidV7(input.request_id))
    return json({ error: "invalid_input" }, { status: 400 });
  try {
    const result = await forward(
      event.platform!.env.COWORK_SERVICE,
      principal.userId,
      input.request_id.toLowerCase(),
      input,
    );
    if (!result) return json({ error: "invalid_input" }, { status: 400 });
    const { status, ...payload } = result;
    return json(payload, { status });
  } catch {
    return json({ error: "cowork_unavailable" }, { status: 503 });
  }
}
