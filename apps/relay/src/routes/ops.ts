import type { Handler } from "hono";
import { verify, bearer, versionType } from "../auth/jwt";
import type { App } from "../env";
import { failure } from "./forward";

export const version: Handler<App> = async (c) => {
  if (!(await verify(c.env, bearer(c.req.raw.headers), versionType))) return failure(401);
  return c.text("ok", 200, {
    "Pontia-Edge-Version": c.env.EDGE_VERSION,
    "cache-control": "no-store",
  });
};
