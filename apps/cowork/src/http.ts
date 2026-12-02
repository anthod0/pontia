import { Hono, type Context } from "hono";
import { cors } from "hono/cors";
import { getCookie } from "hono/cookie";
import { bodyLimit } from "hono/body-limit";
import { jwtVerify } from "jose";
import { z } from "zod";
import { domainError, fail, type Env, type Actor } from "./types";
import type { TeamDurableObject } from "./do/team";
import { id, parse } from "./validation";
type App = {
  Bindings: Env;
  Variables: { actor: Actor; team: DurableObjectStub<TeamDurableObject> };
};
const claims = z.object({
  sub: id,
  user_id: id,
  iat: z.int().nonnegative(),
  exp: z.int(),
  nbf: z.int().optional(),
  display_name: z.string().nullable(),
  avatar_url: z.string().nullable(),
});
export function coworkApp() {
  const app = new Hono<App>().basePath("/api/cowork");
  app.use(
    "*",
    cors({
      origin: (origin, c) => (origin === c.env.PUBLIC_DASHBOARD_ORIGIN ? origin : null),
      credentials: true,
      allowMethods: ["GET", "POST", "PATCH", "PUT", "DELETE", "OPTIONS"],
      allowHeaders: ["content-type"],
    }),
  );
  app.use("*", async (c, next) => {
    const preview = c.req.method === "GET" && /^\/api\/cowork\/invites\/[^/]+$/.test(c.req.path);
    let key = c.req.header("CF-Connecting-IP") ?? "anonymous";
    if (!preview) {
      const token = getCookie(c, "__Host-_at") ?? fail("unauthorized");
      const secret = new TextEncoder().encode(c.env.JWT_SECRET);
      if (secret.length < 32) throw new Error("JWT_SECRET requires 32 bytes");
      try {
        const { payload, protectedHeader } = await jwtVerify(token, secret, {
          algorithms: ["HS256"],
          typ: "at+jwt",
          requiredClaims: ["exp", "iat"],
          maxTokenAge: 900,
        });
        const v = claims.parse(payload);
        if (protectedHeader.typ !== "at+jwt" || v.exp <= v.iat || v.exp - v.iat > 900)
          fail("unauthorized");
        c.set("actor", { userId: v.user_id, displayName: v.display_name, avatarUrl: v.avatar_url });
        key = v.user_id;
      } catch {
        fail("unauthorized");
      }
    }
    if (c.req.method !== "GET" && c.req.header("Origin") !== c.env.PUBLIC_DASHBOARD_ORIGIN)
      fail("forbidden");
    if (!(await c.env.COWORK_RATE_LIMIT.limit({ key })).success) fail("rate_limited");
    await next();
  });
  app.use(
    "*",
    bodyLimit({ maxSize: 128 * 1024, onError: (c) => c.json({ error: "body_too_large" }, 413) }),
  );
  app.onError((e, c) => {
    const failure = domainError(e);
    if (failure) return c.json({ error: failure.error }, failure.status);
    console.error(e);
    return c.json({ error: "internal_error" }, 500);
  });
  return app;
}
export async function json<T>(c: Context<App>, schema: z.ZodType<T>) {
  if (!/^application\/json(?:;|$)/i.test(c.req.header("content-type") ?? "")) fail("invalid_input");
  let value: unknown;
  try {
    value = await c.req.json();
  } catch {
    fail("invalid_input");
  }
  return parse(schema, value);
}
