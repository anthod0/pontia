import type { MiddlewareHandler, Handler } from "hono";
import type { App } from "../env";
import { verify, bearer } from "../auth/jwt";
import { failure, forward, precheck } from "./forward";
const type = "application/pontia-e2e";

export const cors: MiddlewareHandler<App> = async (c, next) => {
  if (c.req.header("origin") !== c.env.DASHBOARD_ORIGIN)
    return c.json({ error: "invalid_origin" }, 403, { "cache-control": "no-store" });
  await next();
  c.res.headers.set("access-control-allow-origin", c.env.DASHBOARD_ORIGIN);
  c.res.headers.set("vary", "Origin");
};

export const preflight: Handler<App> = (c) =>
  c.req.header("access-control-request-method") === "POST"
    ? c.body(null, 204, {
        "access-control-allow-methods": "POST",
        "access-control-max-age": "7200",
        "access-control-allow-headers": "content-type, authorization",
      })
    : failure(403);

export const admission: MiddlewareHandler<App> = async (c, next) => {
  const req = c.req.raw;
  if (req.url.includes("?") || req.headers.get("content-type") !== type) return failure(400);
  const bad = precheck(req.headers);
  if (bad) return bad;
  const claims = await verify(c.env, bearer(req.headers), "JWT");
  if (!claims?.id)
    return c.json({ error: "invalid_admission_token" }, 401, { "cache-control": "no-store" });
  c.set("deviceId", claims.id);
  return next();
};

export const e2e: Handler<App> = async (c) => {
  const res = await forward(
    c.env,
    c.var.deviceId,
    c.req.path,
    c.req.raw,
    new Headers({ "content-type": type }),
  );
  const headers = new Headers();
  if (res.headers.get("content-type") === type) headers.set("content-type", type);
  const cache = res.headers.get("cache-control");
  if (cache) headers.set("cache-control", cache);
  return new Response(res.body, { status: res.status, headers });
};
