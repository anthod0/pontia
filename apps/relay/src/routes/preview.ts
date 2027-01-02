import type { Env } from "../env";
import { strip, cleanCookie, cookieName, validRedirect } from "../auth/cookies";
import { verify, previewType } from "../auth/jwt";
import { filter, Pool } from "../mux/protocol";
import { failure, forward } from "./forward";

async function exchange(request: Request, origin: string) {
  if (request.method !== "POST") return failure(405);
  if (request.headers.get("origin") !== origin) return failure(403);
  if (
    request.headers.get("content-type")?.split(";")[0].trim().toLowerCase() !==
      "application/x-www-form-urlencoded" ||
    !request.body
  )
    return failure(400);
  const reader = request.body.getReader();
  const bytes = new Uint8Array(16384);
  let length = 0;
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    if (length + value.length > bytes.length) {
      void reader.cancel();
      return failure(413);
    }
    bytes.set(value, length);
    length += value.length;
  }
  const form = new URLSearchParams(new TextDecoder().decode(bytes.subarray(0, length)));
  if (
    form.getAll("token").length !== 1 ||
    form.getAll("redirect").length > 1 ||
    [...form.keys()].some((key) => key !== "token" && key !== "redirect")
  )
    return failure(400);
  const redirect = form.get("redirect") ?? "/";
  if (!validRedirect(redirect)) return failure(400);
  return { token: form.get("token"), redirect };
}

export async function preview(request: Request, env: Env, url: URL) {
  const h = new Headers(request.headers);
  const auth = url.pathname === "/__pontia_auth";
  const ws =
    request.method === "GET" &&
    h.get("upgrade")?.toLowerCase() === "websocket" &&
    h
      .get("connection")
      ?.toLowerCase()
      .split(",")
      .some((x) => x.trim() === "upgrade");
  const unsafe = !["GET", "HEAD", "OPTIONS"].includes(request.method);
  if (!auth) {
    if (
      unsafe &&
      h
        .get("sec-fetch-site")
        ?.toLowerCase()
        .split(",")
        .some((s) => s.trim() === "cross-site")
    )
      return failure(403);
    if ((ws || (unsafe && h.has("origin"))) && h.get("origin") !== "https://" + url.host)
      return failure(403);
  }
  const input = auth
    ? await exchange(request, env.DASHBOARD_ORIGIN)
    : { token: strip(h), redirect: undefined };
  if (input instanceof Response) return input;
  const navigation =
    h.get("sec-fetch-mode") === "navigate" || h.get("accept")?.includes("text/html");
  const claims = await verify(env, input.token ?? undefined, previewType, url.host);
  if (!input.token || !claims?.port)
    return failure(
      401,
      navigation ? "Reopen this preview from the Dashboard to renew your session." : undefined,
    );
  if (input.redirect)
    return new Response(null, {
      status: 303,
      headers: {
        location: input.redirect,
        "set-cookie":
          cookieName +
          "=" +
          input.token +
          "; Path=/; HttpOnly; Secure; SameSite=None; Partitioned; Max-Age=" +
          claims.age,
        "cache-control": "no-store",
        "referrer-policy": "no-referrer",
        "x-content-type-options": "nosniff",
      },
    });
  const pool = ws ? Pool.PreviewWs : Pool.PreviewHttp;
  const headers = new Headers(filter([...h], pool));
  headers.delete("host");
  headers.set("x-pontia-preview-token", input.token);
  headers.set("x-pontia-preview-host", url.host);
  const path =
    "/preview/v1/" + (ws ? "ws" : "http") + "/" + claims.port + url.pathname + url.search;
  const res = await forward(env, claims.id, path, request, headers);
  if (res.status === 101) return res;
  if (navigation && res.headers.get("x-pontia-preview-error") === "connection_refused") {
    void res.body?.cancel();
    return failure(
      502,
      "The local application refused the connection. Check that the preview server is running.",
    );
  }
  const out = new Headers(filter([...res.headers], pool, true));
  out.delete("set-cookie");
  for (const cookie of res.headers.getSetCookie()) {
    const clean = cleanCookie(cookie);
    if (clean) out.append("set-cookie", clean);
  }
  return new Response(res.body, { status: res.status, headers: out });
}
