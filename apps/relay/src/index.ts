import { Hono } from "hono";
import type { App } from "./env";
import { preview } from "./routes/preview";
import { admission, cors, e2e, preflight } from "./routes/e2e";
import { version } from "./routes/ops";
import { tunnel } from "./routes/tunnel";
import { authorizeHook, webhook } from "./routes/webhook";
import { failure } from "./routes/forward";
export { DeviceTunnelDO } from "./do/device-tunnel";

const app = new Hono<App>();
app.onError(() => failure(502));
app.use("*", async (c, next) => {
  await next();
  const res = c.res;
  const headers = res.headers;
  headers.set("x-robots-tag", "noindex, nofollow, noarchive, nosnippet");
  const { hostname } = new URL(c.req.url);
  if (hostname === c.env.CONTROL_HOSTNAME) {
    headers.set("strict-transport-security", "max-age=31536000; includeSubDomains");
    headers.set("x-content-type-options", "nosniff");
  } else if (hostname.endsWith("." + c.env.PREVIEW_BASE_HOSTNAME)) {
    const deny = headers
      .get("x-frame-options")
      ?.split(",")
      .some((x) => /^(deny|sameorigin)$/i.test(x.trim()));
    headers.append(
      "content-security-policy",
      "frame-ancestors " + (deny ? "'none'" : c.env.DASHBOARD_ORIGIN),
    );
  }
});
app.use("*", async (c, next) => {
  const url = new URL(c.req.url);
  if (
    url.protocol !== "https:" ||
    url.port ||
    (c.req.header("host") && c.req.header("host") !== url.host)
  )
    return failure(404);
  if (url.host === c.env.CONTROL_HOSTNAME) return next();
  const suffix = "." + c.env.PREVIEW_BASE_HOSTNAME;
  if (!url.host.endsWith(suffix)) return failure(404);
  const label = url.host.slice(0, -suffix.length);
  if (label === "probe")
    return c.req.method === "GET" && url.pathname === "/__pontia_preview_health"
      ? c.text("ok", 200, { "cache-control": "no-store" })
      : failure(404);
  if (!/^[a-z0-9]{1,63}$/.test(label)) return failure(404);
  return preview(c.req.raw, c.env, url);
});
app.get("/healthz", (c) => c.text("ok"));
app.post("/__pontia/version", version);
app.get("/tunnel", tunnel);
for (const path of ["/e2e/v1/sessions", "/e2e/v1/requests"]) {
  app.options(path, cors, preflight);
  app.post(path, cors, admission, e2e);
}
app.post("/hooks", authorizeHook, webhook);
app.post("/hooks/:token", authorizeHook, webhook);
export default app;
