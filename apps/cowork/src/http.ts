import { Hono, type Context } from "hono";
import { cors } from "hono/cors";
import { getCookie } from "hono/cookie";
import { avatarMaxSize } from "./team-avatar";
import { bodyLimit } from "hono/body-limit";
import { jwtVerify } from "jose";
import { z } from "zod";
import { domainError, fail, type Env, type Actor } from "./types";
import type { TeamDurableObject } from "./do/team";
import { id, parse } from "./validation";
type App = {
  Bindings: Env;
  Variables: {
    actor: Actor;
    team: DurableObjectStub<TeamDurableObject>;
    allowPermanentInvites: boolean;
  };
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
      allowHeaders: ["content-type", "if-none-match"],
      exposeHeaders: ["etag", "content-disposition"],
    }),
  );
  app.get("/teams/:tid/ws", async (c, next) => {
    const origin = c.req.header("Origin");
    if (!origin || origin !== c.env.PUBLIC_DASHBOARD_ORIGIN) fail("forbidden");
    if (c.req.header("Upgrade")?.toLowerCase() !== "websocket")
      return c.json({ error: "upgrade_required" }, 426);
    await next();
  });
  app.use("*", async (c, next) => {
    const transfer =
      (c.req.method === "GET" && /^\/api\/cowork\/downloads\/[^/]+$/.test(c.req.path)) ||
      (c.req.method === "PUT" && /^\/api\/cowork\/uploads\/[^/]+$/.test(c.req.path));
    if (transfer) {
      const origin = c.req.header("Origin");
      if (
        c.req.method === "PUT" &&
        origin !== undefined &&
        origin !== c.env.PUBLIC_DASHBOARD_ORIGIN
      )
        fail("forbidden");
      if (
        !(
          await c.env.COWORK_RATE_LIMIT.limit({
            key: c.req.header("CF-Connecting-IP") ?? "anonymous",
          })
        ).success
      )
        fail("rate_limited");
      return next();
    }
    const preview = c.req.method === "GET" && /^\/api\/cowork\/invites\/[^/]+$/.test(c.req.path);
    let key = c.req.header("CF-Connecting-IP") ?? "anonymous";
    const token = getCookie(c, "__Host-_at");
    if (!preview || token) {
      if (!token) fail("unauthorized");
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
        if (!preview) fail("unauthorized");
      }
    }
    if (c.req.method !== "GET" && c.req.header("Origin") !== c.env.PUBLIC_DASHBOARD_ORIGIN)
      fail("forbidden");
    if (!(await c.env.COWORK_RATE_LIMIT.limit({ key })).success) fail("rate_limited");
    const upload =
      c.req.method === "PUT" && /^\/api\/cowork\/teams\/[^/]+\/avatar$/.test(c.req.path);
    return bodyLimit({
      maxSize: upload ? avatarMaxSize : 128 * 1024,
      onError: (c) => c.json({ error: "body_too_large" }, 413),
    })(c, next);
  });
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

export function socketRequest(c: Context<App>) {
  const headers = new Headers(c.req.raw.headers);
  for (const key of c.req.raw.headers.keys()) {
    if (key.toLowerCase().startsWith("x-cowork-")) headers.delete(key);
  }
  const actor = c.var.actor;
  headers.set("X-Cowork-User-Id", actor.userId);
  if (actor.displayName !== null)
    headers.set("X-Cowork-Display-Name", encodeURIComponent(actor.displayName));
  if (actor.avatarUrl !== null)
    headers.set("X-Cowork-Avatar-Url", encodeURIComponent(actor.avatarUrl));
  return new Request(c.req.raw, { headers });
}
