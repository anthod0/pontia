import { createHmac } from "node:crypto";
import { test, expect, beforeAll, afterAll } from "bun:test";
import { Miniflare, Response as MFResponse } from "miniflare";
import { host, vps, user, control, env, device, origin, sign } from "../keys";
import { protocol, Pool } from "../../src/mux/protocol";
import {
  frame,
  parseHead,
  Reset,
  word,
  view,
  encode,
  decode,
  hello,
  Kind,
  head,
  type Frame,
} from "../../src/mux/frame";
import { previewType, hookType, versionType } from "../../src/auth/jwt";
import { wsFrame, WsDecoder } from "../../src/mux/ws-frame";
import { MiB } from "../../src/mux/flow";

let mf: Miniflare;
let redeems = 0;
beforeAll(async () => {
  const build = await Bun.build({
    entrypoints: ["tests/integration/entry.ts"],
    target: "browser",
    external: ["cloudflare:workers"],
  });
  const contents = await build.outputs[0].text();
  mf = new Miniflare({
    workers: [
      {
        config: {
          name: "relay",
          compatibilityDate: "2026-08-11",
          compatibilityFlags: ["enable_request_signal", "request_signal_passthrough"],
          manifest: {
            mainModule: "index.js",
            modulesRoot: process.cwd(),
            modules: { "index.js": { type: "esm", contents } },
          },
          exports: { DeviceTunnelDO: { type: "durable-object", storage: "sqlite" } },
          env: {
            ...Object.fromEntries(
              Object.entries(env).map(([k, value]) => [k, { type: "text" as const, value }]),
            ),
            DEVICE_TUNNEL: {
              type: "durable-object",
              worker: "relay",
              exportName: "DeviceTunnelDO",
            },
          },
        },
        dev: {
          outboundService: {
            type: "fetcher",
            handler: async (req) => {
              if (req.url.startsWith(env.CLOUD_ORIGIN)) {
                redeems++;
                const { ticket } = (await req.json()) as { ticket: string };
                if (ticket === "unavailable") return new MFResponse(null, { status: 500 });
                if (req.headers.get("authorization") !== "Bearer local" || ticket !== "test")
                  return new MFResponse(null, { status: 401 });
                return MFResponse.json({ device_id: device });
              }
              return MFResponse.json({
                host: req.headers.get("x-pontia-gateway-host"),
                proof: req.headers.get("x-pontia-gateway-proof"),
                spoof: req.headers.get("x-internal-device-id"),
                url: req.url,
                cookie: req.headers.get("cookie"),
                body: await req.text(),
              });
            },
          },
        },
      },
    ],
  });
  await mf.ready;
});
afterAll(async () => {
  await mf?.dispose();
});

test("control health is exactly two bytes with security headers", async () => {
  const res = await mf.dispatchFetch(control + "/healthz");
  expect(await res.text()).toBe("ok");
  expect(res.headers.get("x-robots-tag")).toContain("noindex");
  expect(res.headers.get("strict-transport-security")).toContain("includeSubDomains");
});
const upgrade = {
  upgrade: "websocket",
  "sec-websocket-protocol": protocol,
  authorization: "Bearer test",
};

async function connect() {
  const r = await mf.dispatchFetch(control + "/tunnel", { headers: upgrade });
  expect(r.status).toBe(101);
  const ws = r.webSocket!;
  const frames: Frame[] = [];
  let notify: ((f: Frame) => void) | undefined;
  const closed = new Promise<number>((resolve) =>
    ws.addEventListener("close", (e) => resolve(e.code)),
  );
  ws.addEventListener("message", (e) => {
    const f = decode(new Uint8Array(e.data as ArrayBuffer)) as Frame;
    if (notify) {
      const resolve = notify;
      notify = undefined;
      resolve(f);
    } else frames.push(f);
  });
  ws.accept();
  return {
    send: (f: Frame) => ws.send(encode(f)),
    ws,
    closed,
    next: () =>
      frames.length
        ? Promise.resolve(frames.shift()!)
        : new Promise<Frame>((resolve) => {
            notify = resolve;
          }),
  };
}

test("device handshake and E2E upload", async () => {
  const before = redeems;
  const d = await connect();
  expect(redeems).toBe(before + 1);
  d.send(hello(true));
  expect((await d.next()).kind).toBe(Kind.Hello);
  const pending = mf.dispatchFetch(control + "/e2e/v1/requests", {
    method: "POST",
    headers: {
      origin,
      authorization: "Bearer " + (await sign()),
      "content-type": "application/pontia-e2e",
    },
    body: "abc",
  });
  const f = await d.next();
  expect(f.kind).toBe(Kind.Open);
  expect((await d.next()).kind).toBe(Kind.Data);
  expect((await d.next()).kind).toBe(Kind.End);
  d.send(head(f.id, Pool.E2e, 0, [], true, 200));
  expect((await pending).status).toBe(200);
  d.ws.close();
});

const preview = "https://" + host;

async function cookie(aud?: string) {
  return "__Host-pontia_preview=" + (await sign(previewType, aud ? { aud } : {}));
}

async function active() {
  const d = await connect();
  d.send(hello(true));
  expect((await d.next()).kind).toBe(Kind.Hello);
  return d;
}

test("preflight, auth, host and ticket rejection", async () => {
  const before = redeems;
  for (const name of ["unknown.dev", "a.b.pontia.run", env.CONTROL_HOSTNAME + ":8443"]) {
    const r = await mf.dispatchFetch(control + "/healthz", { headers: { "x-test-host": name } });
    expect(r.status).toBe(404);
    expect(r.headers.has("x-robots-tag")).toBeTrue();
  }
  const version = await mf.dispatchFetch(control + "/__pontia/version", {
    method: "POST",
    headers: { authorization: "Bearer " + (await sign(versionType)) },
  });
  expect(version.headers.get("pontia-edge-version")).toBe(env.EDGE_VERSION);
  expect(version.headers.has("pontia-update-nonce")).toBeFalse();
  const path = control + "/e2e/v1/sessions";
  expect((await mf.dispatchFetch(path, { method: "POST" })).status).toBe(403);
  expect(
    (
      await mf.dispatchFetch(path, {
        method: "OPTIONS",
        headers: { origin, "access-control-request-method": "POST" },
      })
    ).status,
  ).toBe(204);
  const denied = await mf.dispatchFetch(path, {
    method: "POST",
    headers: { origin, "content-type": "application/pontia-e2e" },
  });
  expect(denied.status).toBe(401);
  expect(denied.headers.get("x-test-do")).toBe("false");
  expect(denied.headers.get("access-control-allow-origin")).toBe(origin);
  expect((await mf.dispatchFetch(control + "/hooks", { method: "POST" })).status).toBe(401);
  expect(
    (
      await mf.dispatchFetch(control + "/tunnel", {
        headers: { ...upgrade, "sec-websocket-protocol": "bad" },
      })
    ).status,
  ).toBe(400);
  expect(redeems).toBe(before);
  expect(
    (
      await mf.dispatchFetch(control + "/tunnel", {
        headers: { ...upgrade, authorization: "Bearer invalid" },
      })
    ).status,
  ).toBe(401);
});

test("pending hello does not replace active, old requests drain", async () => {
  const d = await active();
  const pending = await connect();
  const req = mf.dispatchFetch(preview + "/", {
    headers: { "x-test-host": host, cookie: await cookie() },
  });
  const open = await d.next();
  pending.send(hello(true));
  expect((await pending.next()).kind).toBe(Kind.Hello);
  expect(await d.next()).toMatchObject({ kind: Kind.GoAway, aux: 1 });
  d.send(head(open.id, Pool.PreviewHttp, 0, [], true, 204));
  expect((await req).status).toBe(204);
  pending.ws.send("text");
  expect(await pending.closed).toBe(1002);
  const big = await connect();
  big.ws.send(new Uint8Array(131073));
  expect(await big.closed).toBe(1009);
});

test("webhook credentials, routing, overload", async () => {
  const d = await active();
  const token = await sign(hookType);
  for (const cloud of [true, false]) {
    const path = control + "/hooks" + (cloud ? "" : "/" + token);
    const headers = new Headers({
      "x-pontia-webhook-authorization": "Bearer sender",
      cookie: "secret",
    });
    if (cloud) headers.set("authorization", "Bearer " + token);
    const req = mf.dispatchFetch(path, { method: "POST", headers: Object.fromEntries(headers) });
    const open = await d.next();
    const { fields, path: uri } = parseHead(open, Pool.Webhook);
    expect(uri).toBe("/webhook/v1/" + user);
    expect(new Headers(fields).get("authorization")).toBe(cloud ? "Bearer sender" : null);
    expect(new Headers(fields).has("cookie")).toBeFalse();
    if (!open.flag) expect((await d.next()).kind).toBe(Kind.End);
    d.send(frame(Kind.Reset, open.id, Reset.Overloaded));
    expect((await req).status).toBe(429);
  }
  d.ws.close();
});

test("preview exchange, CSRF, audience routing and header isolation", async () => {
  const headers = { "x-test-host": host, cookie: (await cookie()) + "; app=1" };
  const auth = await mf.dispatchFetch(preview + "/__pontia_auth", {
    method: "POST",
    redirect: "manual",
    headers: { ...headers, origin, "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ token: await sign(previewType), redirect: "/ok" }).toString(),
  });
  expect(auth.status).toBe(303);
  expect(auth.headers.get("set-cookie")).toContain("Partitioned");
  expect(
    (await mf.dispatchFetch(preview, { method: "POST", headers: { ...headers, origin } })).status,
  ).toBe(403);
  expect(
    (await mf.dispatchFetch(preview, { headers: { ...headers, cookie: await cookie(user) } }))
      .status,
  ).toBe(403);
  const vpsCookie = await cookie(vps);
  const proxy = await mf.dispatchFetch(preview + "/path?x=1", {
    headers: {
      ...headers,
      cookie: vpsCookie,
      "x-pontia-gateway-host": "spoof",
      "x-internal-device-id": "spoof",
    },
  });
  const proof = createHmac("sha256", "abc").update(host).digest("base64url");
  expect(await proxy.json()).toMatchObject({
    host,
    proof,
    spoof: null,
    url: "https://edge.example.com/path?x=1",
    cookie: vpsCookie,
  });
  expect(proxy.headers.get("x-test-do")).toBe("false");
  const body = new URLSearchParams({
    token: await sign(previewType, { aud: vps }),
    redirect: "/ok",
  }).toString();
  const exchange = await mf.dispatchFetch(preview + "/__pontia_auth", {
    method: "POST",
    body,
    headers: { ...headers, origin, "content-type": "application/x-www-form-urlencoded" },
  });
  expect(await exchange.json()).toMatchObject({ body, proof, host });
  expect(exchange.headers.get("x-test-do")).toBe("false");
  const d = await active();
  const req = mf.dispatchFetch(preview + "/path?q=x", { headers });
  const open = await d.next();
  const h = parseHead(open, Pool.PreviewHttp);
  expect(h.path).toBe("/preview/v1/http/5173/path?q=x");
  expect(new Headers(h.fields).get("cookie")).toBe("app=1");
  d.send(
    head(
      open.id,
      Pool.PreviewHttp,
      0,
      [
        ["set-cookie", "a=1; Domain=bad"],
        ["set-cookie", "b=2"],
        ["set-cookie", "__Host-pontia_preview=bad"],
        ["x-frame-options", "DENY"],
      ],
      false,
      200,
    ),
  );
  d.send(frame(Kind.Data, open.id, 0, new TextEncoder().encode("ok"), true));
  const res = await req;
  expect(await res.text()).toBe("ok");
  expect(res.headers.get("content-security-policy")).toContain("'none'");
  expect(res.headers.getSetCookie()).toEqual(["a=1", "b=2"]);
  d.ws.close();
});

test("preview HMR bidirectional and oversized declaration", async () => {
  const d = await active();
  const req = mf.dispatchFetch(preview + "/hmr", {
    headers: {
      "x-test-host": host,
      cookie: await cookie(),
      origin: preview,
      upgrade: "websocket",
      "sec-websocket-protocol": "vite-hmr",
    },
  });
  const open = await d.next();
  expect(parseHead(open, Pool.PreviewWs).path).toBe("/preview/v1/ws/5173/hmr");
  d.send(head(open.id, Pool.PreviewWs, 0, [["sec-websocket-protocol", "vite-hmr"]], false, 200));
  const r = await req;
  expect(r.status).toBe(101);
  const browser = r.webSocket!;
  browser.accept();
  const message = new Promise((resolve) =>
    browser.addEventListener("message", (e) => resolve(e.data)),
  );
  browser.send("hello");
  const data = await d.next();
  expect([...new WsDecoder().push(data.payload)][0].data).toBe("hello");
  d.send(frame(Kind.Data, open.id, 0, wsFrame(1, new TextEncoder().encode("update"))));
  expect(await message).toBe("update");
  const rebuilt = await mf.dispatchFetch(control, { headers: { "x-test-rebuild": device } });
  expect(((await rebuilt.json()) as { preview: unknown }).preview).toMatchObject([
    { id: open.id, ledger: { tx: 262144 - 10, rx: 262144 - 11, consumed: 11 } },
  ]);
  const http = mf.dispatchFetch(preview, {
    headers: { "x-test-host": host, cookie: await cookie() },
  });
  const ping = await d.next();
  expect(ping.kind).toBe(Kind.Ping);
  const after = await d.next();
  expect(after.id).not.toBe(open.id);
  d.send({ ...ping, flag: true });
  d.send(head(after.id, Pool.PreviewHttp, 0, [], true, 200));
  expect((await http).status).toBe(200);
  browser.send("again");
  expect(await d.next()).toMatchObject({ kind: Kind.Data, id: open.id });
  const closed = new Promise((resolve) =>
    browser.addEventListener("close", (e) => resolve(e.code)),
  );
  d.send(frame(Kind.Data, open.id, 0, new Uint8Array([2, ...word(4 * MiB + 1)])));
  expect(await closed).toBe(1009);
  expect((await d.next()).kind).toBe(Kind.Data);
  expect(await d.next()).toMatchObject({ kind: Kind.Reset, aux: Reset.Cancel });
  d.ws.close();
});

test("SSE flush, consume credit and cancel", async () => {
  const d = await active();
  const req = mf.dispatchFetch(preview + "/events", {
    headers: { "x-test-host": host, cookie: await cookie() },
  });
  const open = await d.next();
  d.send(head(open.id, Pool.PreviewHttp, 0, [["content-type", "text/event-stream"]], false, 200));
  d.send(frame(Kind.Data, open.id, 0, new Uint8Array([65])));
  const reader = (await req).body!.getReader();
  expect((await reader.read()).value![0]).toBe(65);
  for (let i = 0; i < 2; i++) d.send(frame(Kind.Data, open.id, 0, new Uint8Array(65536)));
  let n = 0;
  while (n < 131072) n += (await reader.read()).value!.length;
  const grant = await d.next();
  expect(view(grant.payload).getUint32(0)).toBe(131073);
  await reader.cancel();
  expect(await d.next()).toMatchObject({ kind: Kind.Reset, aux: Reset.Cancel });
  d.ws.close();
});

test("malformed, late and over-credit streams remain isolated", async () => {
  const d = await active();
  d.send(frame(Kind.End, 7));
  d.send(frame(Kind.Reset, 7));
  d.send(head(7, Pool.E2e, 0, [], false, 200));
  expect(await d.next()).toMatchObject({ kind: Kind.Reset, id: 7, aux: Reset.Cancel });
  d.send(frame(Kind.Data, 9));
  expect(await d.next()).toMatchObject({ kind: Kind.Reset, id: 9, aux: Reset.Protocol });
  const headers = { "x-test-host": host, cookie: await cookie() };
  const bad = mf.dispatchFetch(preview + "/stall", { headers });
  const a = await d.next();
  const good = mf.dispatchFetch(preview, { headers });
  const b = await d.next();
  d.send(head(a.id, Pool.PreviewHttp, 0, [], false, 200));
  const block = new Uint8Array(100000);
  for (let i = 0; i < 3; i++) d.send(frame(Kind.Data, a.id, 0, block));
  expect(await d.next()).toMatchObject({ kind: Kind.Reset, id: a.id, aux: Reset.Flow });
  d.send(head(b.id, Pool.PreviewHttp, 0, [], true, 204));
  expect((await good).status).toBe(204);
  expect((await bad).status).toBe(200);
  d.ws.close();
});

test("preview WS rejection, upstream message and uncredited queue limits", async () => {
  const d = await active();
  const headers = {
    "x-test-host": host,
    cookie: await cookie(),
    origin: preview,
    upgrade: "websocket",
  };
  for (const size of [0, 2 * MiB, 4 * MiB + 1]) {
    const req = mf.dispatchFetch(preview, { headers });
    const open = await d.next();
    d.send(head(open.id, Pool.PreviewWs, 0, [], !size, size ? 200 : 502));
    const res = await req;
    if (!size) {
      expect(res.status).toBe(502);
      expect((await d.next()).kind).toBe(Kind.End);
      continue;
    }
    const ws = res.webSocket!;
    ws.accept();
    const closed = new Promise((resolve) => ws.addEventListener("close", (e) => resolve(e.code)));
    ws.send(new Uint8Array(size));
    if (size > 4 * MiB) expect((await d.next()).kind).toBe(Kind.Data);
    expect(await d.next()).toMatchObject({
      kind: Kind.Reset,
      aux: size > 4 * MiB ? Reset.Cancel : Reset.Flow,
    });
    expect(await closed).toBe(size > 4 * MiB ? 1009 : 1008);
  }
  d.ws.close();
});

test("webhook body precheck and streamed cutoff at 2 MiB", async () => {
  const d = await active();
  const headers = { authorization: "Bearer " + (await sign(hookType)) };
  const large = new Uint8Array(2 * MiB + 1);
  const pre = await mf.dispatchFetch(control + "/hooks", { method: "POST", headers, body: large });
  expect(pre.status).toBe(413);
  expect(pre.headers.get("x-test-do")).toBe("false");
  let left = large.length;
  const req = fetch(new URL("/hooks", await mf.ready), {
    keepalive: false,
    method: "POST",
    headers,
    body: new ReadableStream({
      pull(c) {
        if (!left) return c.close();
        const n = Math.min(left, 65536);
        c.enqueue(new Uint8Array(n));
        left -= n;
      },
    }),
  });
  const open = await d.next();
  let bytes = 0;
  while (true) {
    const f = await d.next();
    if (f.kind === Kind.Reset) {
      expect(f.aux).toBe(Reset.TooLarge);
      break;
    }
    expect(f.kind).toBe(Kind.Data);
    bytes += f.payload.length;
    d.send(frame(Kind.Credit, open.id, 0, word(f.payload.length)));
  }

  expect(bytes).toBeLessThanOrEqual(2 * MiB);
  expect((await req).status).toBe(413);
  d.ws.close();
}, 15000);

test("10 MiB download never spends ungranted credit", async () => {
  const d = await active();
  const req = mf.dispatchFetch(preview, {
    headers: { "x-test-host": host, cookie: await cookie() },
  });
  const open = await d.next();
  d.send(head(open.id, Pool.PreviewHttp, 0, [], false, 200));
  const total = 10 * MiB;
  const download = (async () => {
    const reader = (await req).body!.getReader();
    let bytes = 0;
    while (true) {
      const { done, value } = await reader.read();
      if (done) return bytes;
      bytes += value.length;
      await Bun.sleep(1);
    }
  })();
  let tx = parseHead(open, Pool.PreviewHttp).credit,
    sent = 0;
  while (sent < total) {
    if (!tx) {
      const grant = await d.next();
      expect(grant.kind).toBe(Kind.Credit);
      tx += view(grant.payload).getUint32(0);
    }
    const n = Math.min(tx, 65536);
    tx -= n;
    sent += n;
    d.send(frame(Kind.Data, open.id, 0, new Uint8Array(n), sent === total));
  }

  expect(await download).toBe(total);
  d.ws.close();
}, 15000);

test("invalid credentials, request shape and size never access the namespace", async () => {
  const type = "application/pontia-e2e";
  const admission = { origin, "content-type": type, authorization: "Bearer " + (await sign()) };
  const hook = await sign(hookType);
  const p = { "x-test-host": host, cookie: await cookie() };
  const requests: [string, Record<string, string>, number, string?, string?][] = [
    ["/tunnel", { ...upgrade, authorization: "Bearer unavailable" }, 503, "GET"],
    ["/tunnel", { ...upgrade, authorization: "Bearer a b" }, 401, "GET"],
    ["/e2e/v1/requests?x=1", admission, 400],
    ["/e2e/v1/requests", { ...admission, "content-type": "text/plain" }, 400],
    ["/e2e/v1/requests", admission, 413, "POST", "a".repeat(2 * MiB + 1)],
    ["/hooks/" + hook, { authorization: "Bearer " + hook }, 401],
    ["/hooks", { authorization: "Bearer " + hook, "x-pontia-webhook-authorization": "a, b" }, 400],
    ["/hooks", { authorization: "Bearer " + hook, "x-large": "x".repeat(8193) }, 400],
    [
      "/__pontia_auth",
      { ...p, origin, "content-type": "application/x-www-form-urlencoded" },
      413,
      "POST",
      "a".repeat(16385),
    ],
    ["/", { "x-test-host": "other.pontia.run", cookie: p.cookie }, 401, "GET"],
    ["/", { ...p, cookie: p.cookie + "; " + p.cookie }, 401, "GET"],
    ["/", { ...p, "sec-fetch-site": "cross-site" }, 403],
    ["/", { ...p, upgrade: "websocket", origin }, 403, "GET"],
  ];
  for (const [path, headers, status, method = "POST", body] of requests) {
    const r = await mf.dispatchFetch(control + path, { method, headers, body });
    expect(r.status).toBe(status);
    expect(r.headers.get("x-test-do")).toBe("false");
    expect(r.headers.has("x-robots-tag")).toBeTrue();
  }
});

test("preview probe, navigation error pages and reset status mapping", async () => {
  const probe = await mf.dispatchFetch(preview + "/__pontia_preview_health", {
    headers: { "x-test-host": "probe.pontia.run" },
  });
  expect(await probe.text()).toBe("ok");
  const nav = { "x-test-host": host, accept: "text/html" };
  const denied = await mf.dispatchFetch(preview, { headers: nav });
  expect(denied.status).toBe(401);
  expect(await denied.text()).toContain("Dashboard");
  const d = await active();
  const headers = { ...nav, cookie: await cookie() };
  const refused = mf.dispatchFetch(preview, { headers });
  d.send(
    head(
      (await d.next()).id,
      Pool.PreviewHttp,
      0,
      [["x-pontia-preview-error", "connection_refused"]],
      true,
      502,
    ),
  );
  expect(await (await refused).text()).toContain("refused");
  for (const [aux, status] of [
    [Reset.Idle, 504],
    [Reset.Internal, 502],
    [Reset.Shutdown, 503],
    [Reset.Overloaded, 503],
  ]) {
    const req = mf.dispatchFetch(preview, { headers });
    d.send(frame(Kind.Reset, (await d.next()).id, aux));
    expect((await req).status).toBe(status);
  }
  d.ws.close();
});

test("pending Hello alarm and unanswered wake probe both expire", async () => {
  const d = await active();
  const pending = await connect();
  const rebuild = async () =>
    (await mf.dispatchFetch(control, { headers: { "x-test-rebuild": device } })).json() as Promise<{
      devices: string[];
    }>;
  expect((await rebuild()).devices.sort()).toEqual(["active", "pending"]);
  const res = mf.dispatchFetch(preview, {
    headers: { "x-test-host": host, cookie: await cookie() },
  });
  expect((await d.next()).kind).toBe(Kind.Ping);
  expect((await d.next()).kind).toBe(Kind.Open);
  expect((await res).status).toBe(503);
  expect(await d.closed).toBe(1001);
  expect((await rebuild()).devices).toEqual([]);
  pending.ws.close();
}, 12000);

test("webhook rate window rejects the 33rd call with free slots", async () => {
  const d = await active();
  d.ws.addEventListener("message", (e) => {
    const f = decode(new Uint8Array(e.data as ArrayBuffer));
    if (typeof f === "number") return;
    if (f.kind === Kind.Open) d.send(head(f.id, Pool.Webhook, 0, [], true, 204));
  });
  const headers = { authorization: "Bearer " + (await sign(hookType)) };
  const call = async () =>
    (await mf.dispatchFetch(control + "/hooks", { method: "POST", headers })).status;
  for (let batch = 0; batch < 4; batch++)
    expect(await Promise.all(Array.from({ length: 8 }, call))).toEqual(Array(8).fill(204));
  expect(await call()).toBe(429);
  d.ws.close();
});
