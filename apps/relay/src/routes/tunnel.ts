import type { Handler } from "hono";
import type { App } from "../env";
import { protocol } from "../mux/protocol";
import { bearer, device } from "../auth/jwt";
import { failure, forward } from "./forward";

export const tunnel: Handler<App> = async (c) => {
  const h = c.req.raw.headers;
  if (
    c.req.method !== "GET" ||
    h.get("upgrade")?.toLowerCase() !== "websocket" ||
    !h
      .get("sec-websocket-protocol")
      ?.split(",")
      .some((p) => p.trim() === protocol)
  )
    return failure(400);
  const denied = () =>
    new Response(null, { status: 401, headers: { "www-authenticate": "Bearer" } });
  const ticket = bearer(h);
  if (!ticket) return denied();
  try {
    const req = new Request(c.env.CLOUD_ORIGIN + "/api/edge/tunnel-tickets/redeem", {
      method: "POST",
      headers: {
        authorization: "Bearer " + c.env.EDGE_SERVICE_CREDENTIAL,
        "content-type": "application/json",
      },
      body: JSON.stringify({ ticket }),
      redirect: "manual",
      signal: AbortSignal.timeout(10000),
    });
    const res = await (c.env.CLOUD ? c.env.CLOUD.fetch(req) : fetch(req));
    if (res.status === 401) return denied();
    if (!res.ok) return failure(503);
    const { device_id } = (await res.json()) as { device_id: unknown };
    if (!device(device_id)) return failure(503);
    return forward(
      c.env,
      device_id.toLowerCase(),
      "/tunnel",
      c.req.raw,
      new Headers({ upgrade: "websocket", "sec-websocket-protocol": protocol }),
    );
  } catch {
    return failure(503);
  }
};
