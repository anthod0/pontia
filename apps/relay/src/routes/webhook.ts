import type { Handler, MiddlewareHandler } from "hono";
import type { App } from "../env";
import { verify, bearer, hookType } from "../auth/jwt";
import { failure, forward, precheck } from "./forward";

export const authorizeHook: MiddlewareHandler<App> = async (c, next) => {
  const h = c.req.raw.headers;
  const cloud = c.req.path === "/hooks";
  const token = cloud ? bearer(h) : h.has("authorization") ? undefined : c.req.param("token");
  const claims = await verify(c.env, token, hookType);
  if (!claims?.hook) return failure(401);
  c.set("deviceId", claims.id);
  c.set("hookId", claims.hook);
  return next();
};

export const webhook: Handler<App> = (c) => {
  const h = new Headers(c.req.raw.headers);
  const bad = precheck(h);
  if (bad) return bad;
  h.delete("authorization");
  const sender = h.get("x-pontia-webhook-authorization");
  if (c.req.path === "/hooks" && sender !== null) {
    if (sender.includes(",")) return failure(400);
    h.set("authorization", sender);
  }
  return forward(c.env, c.var.deviceId, "/webhook/v1/" + c.var.hookId, c.req.raw, h);
};
