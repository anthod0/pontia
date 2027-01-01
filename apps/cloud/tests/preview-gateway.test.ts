import { mkdtempDisposable } from "node:fs/promises";
import type { IncomingMessage, ServerResponse } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Miniflare } from "miniflare";
import { afterEach, expect, mock, test } from "bun:test";
import { base64url, SignJWT } from "jose";
import gateway from "../src/preview-gateway";
import { officialPreviewHostname } from "../src/lib/server/remote-access/preview-token";
import { mockProvider } from "./provider";

const host = "5f7b1993e1efdfa24bdafd280e15244e77a8374c9a2081e6.pontia.run";
const aud = "01a0e686-24d4-75e8-866d-5710ffe3b2b5";
const did = "0195e7c1-1b22-7c33-9d44-123456789abc";
const origin = "https://edge.example.com:8443";
const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
const env = {
  E2E_CAPABILITY_VERIFICATION_KEY: base64url.encode(
    new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey)),
  ),
  PREVIEW_VPS_ROUTES: JSON.stringify({
    [aud]: { origin, key: "8hMRye2DlIO9RNKWgJ9aAvh9yzOzS8qMf8QjU96m5lI" },
  }),
};

function sign(overrides: Record<string, unknown> = {}) {
  const iat = Math.floor(Date.now() / 1000);
  return new SignJWT({
    aud,
    did,
    sub: crypto.randomUUID(),
    port: 5173,
    preview_host: host,
    purpose: "localhost_preview",
    iat,
    exp: iat + 14400,
    ...overrides,
  })
    .setProtectedHeader({ alg: "EdDSA", typ: "pontia-preview+jwt" })
    .sign(pair.privateKey);
}

afterEach(() => mock.restore());

test("the official label isolates devices and edges", async () => {
  expect(await officialPreviewHostname(aud, did, 5173)).toBe(host);
  expect(await officialPreviewHostname(aud, aud, 5173)).not.toBe(host);
  expect(await officialPreviewHostname(did, did, 5173)).not.toBe(host);
});

test("forwards only to the verified audience and replaces external forwarding headers", async () => {
  const token = await sign();
  const provider = mockProvider(async () => new Response(null, { status: 303 }));
  const form = new URLSearchParams({ token, redirect: "/hmr?q=x" });
  const cookie = "__Host-pontia_preview=" + token;
  for (const [i, req] of [
    new Request("https://" + host + "/__pontia_auth", {
      method: "POST",
      body: form,
      headers: { Origin: "https://app.pontia.dev" },
    }),
    new Request("https://" + host + "/hmr?q=x", {
      headers: {
        Cookie: cookie,
        Upgrade: "websocket",
        Connection: "Upgrade",
        Origin: "https://" + host,
      },
    }),
  ].entries()) {
    req.headers.set("x-pontia-gateway-proof", "spoof");
    req.headers.set("x-pontia-preview-token", "spoof");
    req.headers.set("x-forwarded-host", "spoof");
    expect((await gateway.fetch(req, env)).status).toBe(303);
    const [url, options] = provider.mock.calls[i];
    expect(url.toString()).toBe(origin + (i ? "/hmr?q=x" : "/__pontia_auth"));
    expect(options?.redirect).toBe("manual");
    const headers = new Headers(options?.headers);
    expect(headers.get("x-pontia-gateway-host")).toBe(host);
    expect(headers.get("x-pontia-gateway-proof")).toBe(
      "Ic1zAca-llVp3cji-R7BxDDW_DyjT08cqQQ59zt9Wd8",
    );
    expect(headers.has("x-pontia-preview-token")).toBe(false);
    expect(headers.has("x-forwarded-host")).toBe(false);
    expect(headers.get("origin")).toBe(req.headers.get("origin"));
    if (i) {
      expect(headers.get("cookie")).toBe(cookie);
      expect(headers.get("upgrade")).toBe("websocket");
    } else expect(await new Response(options?.body).text()).toBe(form.toString());
  }
});

test("rejects invalid bindings, tokens, hosts and unknown audiences before fetch", async () => {
  const provider = mockProvider(async () => new Response());
  const send = (token: string, name = host) =>
    gateway.fetch(
      new Request("https://" + name + "/", {
        headers: { Cookie: "__Host-pontia_preview=" + token },
      }),
      env,
    );
  const valid = await sign();
  for (const name of ["a.b.pontia.run", "a.pontia.run.example", "probe.pontia.run", host + ":8443"])
    expect((await send(valid, name)).status).toBe(404);
  for (const claims of [
    { preview_host: undefined },
    { preview_host: "b.pontia.run" },
    { port: 22 },
    { did: crypto.randomUUID() },
    { sub: "" },
    { exp: 1 },
    { iat: 1 },
    { purpose: "other" },
  ])
    expect((await send(await sign(claims))).status).toBe(401);
  expect((await send(valid + "x")).status).toBe(401);
  expect((await send(valid + "; __Host-pontia_preview=" + valid)).status).toBe(401);
  expect((await send(await sign({ aud: crypto.randomUUID() }))).status).toBe(403);
  expect(
    await (
      await gateway.fetch(new Request("https://probe.pontia.run/__pontia_preview_health"), env)
    ).text(),
  ).toBe("ok");
  expect(provider).not.toHaveBeenCalled();
});

test("workerd preserves the 303 exchange and forwards the cookie to HTTPS", async () => {
  await using root = await mkdtempDisposable(join(tmpdir(), "pontia-preview-"));
  const bundle = await Bun.build({
    entrypoints: [new URL("../src/preview-gateway.ts", import.meta.url).pathname],
    target: "browser",
  });
  const token = await sign();
  const cookie = "__Host-pontia_preview=" + token;
  const runtime = new Miniflare({
    resourcePersistencePath: join(root.path, "storage"),
    resourceTmpPath: join(root.path, "tmp"),
    workers: [
      {
        config: {
          name: "preview-test",
          compatibilityDate: "2026-08-11",
          manifest: {
            mainModule: "index.js",
            modulesRoot: root.path,
            modules: {
              "gateway.js": { type: "esm", contents: await bundle.outputs[0].text() },
              "index.js": {
                type: "esm",
                contents: `import gateway from "./gateway.js";
                export default {
                  fetch(req) {
                    // Miniflare's local listener supplies its own loopback origin.
                    const url = "https://${host}" + new URL(req.url).pathname;
                    const external = new Request(url, req);
                    external.headers.set("host", "${host}");
                    return gateway.fetch(external, ${JSON.stringify(env)});
                  }
                }`,
              },
            },
          },
        },
        dev: {
          outboundService: {
            type: "node-handler",
            handler(req: IncomingMessage, res: ServerResponse) {
              if (
                req.headers["x-pontia-gateway-host"] !== host ||
                req.headers.host !== "edge.example.com:8443"
              ) {
                res.writeHead(400).end();
                return;
              }
              if (req.method === "POST") {
                let body = "";
                req.on("data", (chunk) => {
                  body += chunk;
                });
                req.on("end", () => {
                  if (new URLSearchParams(body).get("token") !== token) res.writeHead(401).end();
                  else
                    res
                      .writeHead(303, {
                        Location: "/app",
                        "Set-Cookie": cookie + "; Secure; HttpOnly; Path=/",
                      })
                      .end();
                });
              } else res.end(req.headers.cookie === cookie ? "ok" : "missing");
            },
          },
        },
      },
    ],
  });
  try {
    const response = await runtime.dispatchFetch("https://" + host + "/__pontia_auth", {
      method: "POST",
      headers: {
        Origin: "https://app.pontia.dev",
        "Content-Type": "application/x-www-form-urlencoded",
      },
      body: "token=" + token,
      redirect: "manual",
    });
    expect(response.status).toBe(303);
    expect(response.headers.get("location")).toBe("/app");
    expect(response.headers.has("set-cookie")).toBe(true);
    const app = await runtime.dispatchFetch("https://" + host + "/app", {
      headers: { Cookie: cookie },
    });
    expect(await app.text()).toBe("ok");
  } finally {
    await runtime.dispose();
  }
});
