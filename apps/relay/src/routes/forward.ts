import type { Env } from "../env";
import { filter, fits, route, Pool } from "../mux/protocol";
import { MiB } from "../mux/flow";

export function failure(status: number, html?: string) {
  return new Response(html ? "<!doctype html><title>Preview</title><p>" + html + "</p>" : null, {
    status,
    headers: {
      "cache-control": "no-store",
      ...(html ? { "content-type": "text/html; charset=utf-8" } : {}),
    },
  });
}

export function precheck(h: Headers) {
  if (h.has("trailer")) return failure(400);
  if (Number(h.get("content-length")) > 2 * MiB) return failure(413);
}

export async function forward(
  env: Env,
  id: string,
  path: string,
  request: Request,
  headers: Headers,
) {
  const ws = path.startsWith("/preview/v1/ws/");
  const pool = route(path, ws ? "POST" : request.method);
  if (path !== "/tunnel") {
    if (!pool) return failure(400);
    const fields = filter(
      [...headers].filter(([name]) => !name.startsWith("x-internal-")),
      pool,
      false,
      true,
    );
    if (!fits(fields, pool)) return failure(400);
    headers = new Headers(fields);
    if (pool === Pool.PreviewWs) headers.set("upgrade", "websocket");
  }
  try {
    const stub = env.DEVICE_TUNNEL.get(env.DEVICE_TUNNEL.idFromName(id));
    const res = await stub.fetch("https://do.internal" + path, {
      method: request.method,
      headers,
      body: request.body,
      redirect: "manual",
      signal: request.signal,
    });
    return new Response(res.body, {
      status: res.status,
      headers: res.headers,
      webSocket: res.webSocket,
    });
  } catch {
    return failure(503);
  }
}
