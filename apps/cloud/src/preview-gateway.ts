import {
  isEdgePort,
  isOfficialPreviewHost,
  isValidEdgeHostname,
} from "@pontia/remote-access-core/edgeEndpoint";
import { base64url, jwtVerify } from "jose";
import { validate, version } from "uuid";

type GatewayEnv = {
  E2E_CAPABILITY_VERIFICATION_KEY: string;
  // Secret JSON map keyed by edge ID. key = base64url(SHA256("pontia-preview-gateway-v1\0" || raw edge secret)).
  PREVIEW_VPS_ROUTES: string;
};

function failure(status: number) {
  return new Response(null, { status, headers: { "Cache-Control": "no-store" } });
}

async function exchange(request: Request) {
  if (request.method !== "POST") return failure(405);
  if (request.headers.get("origin") !== "https://app.pontia.dev") return failure(403);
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
  const body = bytes.slice(0, length);
  const form = new URLSearchParams(new TextDecoder().decode(body));
  if (
    form.getAll("token").length !== 1 ||
    form.getAll("redirect").length > 1 ||
    [...form.keys()].some((key) => key !== "token" && key !== "redirect")
  )
    return failure(400);
  return { token: form.get("token"), body };
}

function cookie(request: Request) {
  const values = request.headers
    .get("cookie")
    ?.split(";")
    .map((p) => p.trim())
    .filter((p) => p.split("=", 1)[0].trim() === "__Host-pontia_preview");
  return values?.length === 1 ? values[0].slice("__Host-pontia_preview=".length) : null;
}

async function audience(token: string, host: string, env: GatewayEnv) {
  const key = await crypto.subtle.importKey(
    "raw",
    new Uint8Array(base64url.decode(env.E2E_CAPABILITY_VERIFICATION_KEY)),
    "Ed25519",
    false,
    ["verify"],
  );
  const { payload, protectedHeader } = await jwtVerify(token, key, { algorithms: ["EdDSA"] });
  const { aud, did, port, sub, iat, exp } = payload;
  if (
    protectedHeader.typ !== "pontia-preview+jwt" ||
    payload.purpose !== "localhost_preview" ||
    payload.preview_host !== host ||
    typeof aud !== "string" ||
    !validate(aud) ||
    typeof did !== "string" ||
    !validate(did) ||
    version(did) !== 7 ||
    !sub ||
    !validate(sub) ||
    version(sub) === 0 ||
    !isEdgePort(port) ||
    typeof iat !== "number" ||
    typeof exp !== "number" ||
    !Number.isSafeInteger(iat) ||
    !Number.isSafeInteger(exp) ||
    iat < 0 ||
    iat > Math.floor(Date.now() / 1000) ||
    exp - iat > 14400
  )
    return null;
  return aud;
}

export default {
  async fetch(request: Request, env: GatewayEnv): Promise<Response> {
    const url = new URL(request.url);
    if (
      url.protocol !== "https:" ||
      url.port ||
      (request.headers.has("host") && request.headers.get("host") !== url.host)
    )
      return failure(404);
    if (
      url.host === "probe.pontia.run" &&
      request.method === "GET" &&
      url.pathname === "/__pontia_preview_health"
    )
      return new Response("ok", { headers: { "Cache-Control": "no-store" } });
    if (!isOfficialPreviewHost(url.host)) return failure(404);
    const input =
      url.pathname === "/__pontia_auth"
        ? await exchange(request)
        : { token: cookie(request), body: request.body };
    if (input instanceof Response) return input;
    if (!input.token) return failure(401);
    const aud = await audience(input.token, url.host, env).catch(() => null);
    if (!aud) return failure(401);
    try {
      const routes: Record<string, { origin: string; key: string }> = JSON.parse(
        env.PREVIEW_VPS_ROUTES,
      );
      const route = routes[aud];
      if (!route) return failure(403);
      const upstream = new URL(route.origin);
      if (
        upstream.protocol !== "https:" ||
        upstream.origin !== route.origin ||
        !isValidEdgeHostname(upstream.hostname) ||
        upstream.hostname.endsWith(".pontia.run") ||
        !isEdgePort(Number(upstream.port || 443))
      )
        return failure(502);
      upstream.pathname = url.pathname;
      upstream.search = url.search;
      const headers = new Headers(request.headers);
      for (const name of request.headers.keys()) {
        if (
          name.startsWith("x-pontia-") ||
          name.startsWith("x-forwarded-") ||
          name === "forwarded" ||
          name === "host"
        )
          headers.delete(name);
      }
      const key = await crypto.subtle.importKey(
        "raw",
        new Uint8Array(base64url.decode(route.key)),
        { name: "HMAC", hash: "SHA-256" },
        false,
        ["sign"],
      );
      const proof = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(url.host));
      headers.set("x-pontia-gateway-host", url.host);
      headers.set("x-pontia-gateway-proof", base64url.encode(new Uint8Array(proof)));
      return await fetch(upstream, {
        method: request.method,
        headers,
        body: input.body,
        redirect: "manual",
        cache: "no-store",
      });
    } catch {
      return failure(502);
    }
  },
};
