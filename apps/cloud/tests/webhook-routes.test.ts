import { beforeEach, expect, test } from "bun:test";
import { sha256Base64url } from "@pontia/cloud-auth";
import { authSessions, devices, edges, users } from "@pontia/cloud-db/schema";
import { base64url, generateKeyPair, jwtVerify } from "jose";
import { v7 } from "uuid";
import { POST as forward } from "../src/routes/api/hooks/[token]/+server";
import { POST } from "../src/routes/api/remote/devices/[device_id]/webhook-routes/+server";
import { testDatabase } from "./database";

const database = testDatabase();
const sessionId = v7();
const edgeId = v7();
const hook_id = "019b2c3d-4e5f-7a6b-8c9d-0e1f2a3b4c5d";
const secret = base64url.encode(new Uint8Array(32).fill(31));
const credential = `ptr_v1_${sessionId}_${secret}`;
const pair = await generateKeyPair("EdDSA", { extractable: true });
const signingKey = base64url.encode(
  new Uint8Array(await crypto.subtle.exportKey("pkcs8", pair.privateKey)),
);
let deviceId: string;

beforeEach(async () => {
  deviceId = v7();
  const { db } = database;
  await db.insert(users).values([{ id: "owner" }, { id: "other" }]);
  await db.insert(authSessions).values({
    id: sessionId,
    userId: "owner",
    kind: "cli",
    tokenHash: await sha256Base64url(secret),
  });
  await db.insert(edges).values({
    id: edgeId,
    userId: "owner",
    name: "Edge",
    tunnelUrl: "wss://edge.example.com/tunnel",
    serviceCredentialHash: "unused",
  });
  await db.insert(devices).values({
    id: deviceId,
    userId: "owner",
    edgeId,
    handle: "webhook-device",
    name: "Device",
  });
});

async function issue(body: unknown, token = credential, key = signingKey) {
  const request = new Request(`https://example.com/api/remote/devices/${deviceId}/webhook-routes`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ action: "create", ...(body as object) }),
  });
  const response = await POST({
    request,
    params: { device_id: deviceId },
    platform: { env: { DB: database.binding, E2E_CAPABILITY_SIGNING_KEY: key } },
  } as unknown as Parameters<typeof POST>[0]);
  expect(response.headers.get("cache-control")).toBe("no-store");
  return response;
}

async function expectError(response: Response, status: number, error: string) {
  expect(response.status).toBe(status);
  expect((await response.json()) as { error: string }).toEqual({ error });
}

test("only the CLI owner can manage a webhook route", async () => {
  await expectError(await issue({ hook_id }, "invalid"), 401, "invalid_credentials");
  await database.db.update(devices).set({ userId: "other" });
  await expectError(await issue({ hook_id }), 404, "device_not_found");
});

test("rejects noncanonical hooks", async () => {
  for (const body of [
    {},
    { hook_id: hook_id.toUpperCase() },
    { hook_id: "00000000-0000-0000-0000-000000000000" },
  ]) {
    await expectError(await issue(body), 400, "invalid_request");
  }
});

test("limits repeated issuance even when hook IDs change", async () => {
  for (let i = 0; i < 20; i++) expect((await issue({ hook_id: v7() })).status).toBe(200);
  await expectError(await issue({ hook_id }), 429, "rate_limited");
});

test("a fixed URL follows the device and forwards signed bytes without browser credentials", async () => {
  const { hook_url } = (await (await issue({ hook_id })).json()) as { hook_url: string };
  expect(hook_url).toStartWith("https://example.com/api/hooks/");
  const body = new Uint8Array([0, 255, 13, 10]);
  const headers = {
    "content-type": "application/octet-stream",
    "x-hub-signature-256": "sha256=abc",
    "x-github-event": "push",
    "sentry-hook-signature": "abc123",
    "sentry-hook-resource": "issue",
    "sentry-hook-timestamp": "123",
    "request-id": "req-1",
    "x-shopify-hmac-sha256": "YWJjZA==",
    "x-shopify-topic": "orders/create",
    "x-shopify-webhook-id": "delivery",
    "x-shopify-shop-domain": "example.myshopify.com",
    "x-github-delivery": "abc",
    "x-webhook-signature-256": "sha256=def",
    "custom-signature": "abc",
    "webhook-signature": "v1,test",
  };
  let target = edgeId;
  let origin = "https://edge.example.com";
  const calls: Request[] = [];
  let redirect: RequestRedirect | undefined;
  const send = (extra: Record<string, string> = {}) =>
    forward({
      request: new Request(hook_url, {
        method: "POST",
        body,
        headers: {
          ...headers,
          ...extra,
          connection: "X-Remove",
          "x-remove": "hop",
          "cf-ray": "test",
          "x-forwarded-host": "host",
          "x-pontia-user": "test",
          "x-webhook-secret": "private",
          "x-gitlab-token": "private",
          "x-pontia-webhook-authorization": "spoofed",
          "x-webhook-token": "shared",
          authorization: "Bearer fake",
          cookie: "x=y",
        },
      }),
      params: { token: hook_url.split("/").pop() },
      platform: { env: { DB: database.binding, E2E_CAPABILITY_SIGNING_KEY: signingKey } },
      fetch: async (url: string, init: RequestInit) => {
        redirect = init.redirect;
        calls.push(new Request(url, init));
        return new Response(null, { status: [503, 202, 307][calls.length - 1] });
      },
    } as unknown as Parameters<typeof forward>[0]);
  async function verify(request: Request) {
    expect(request.url).toBe(origin + "/hooks");
    expect(redirect).toBe("manual");
    expect(request.headers.has("x-webhook-secret")).toBe(false);
    expect(request.headers.has("x-gitlab-token")).toBe(false);
    expect(new Uint8Array(await request.arrayBuffer())).toEqual(body);
    for (const [key, value] of Object.entries(headers))
      expect(request.headers.get(key)).toBe(value);
    expect(request.headers.get("x-pontia-webhook-authorization")).toBe("Bearer fake");
    expect(request.headers.get("x-webhook-token")).toBe("shared");
    expect(request.headers.has("cookie")).toBe(false);
    for (const name of ["connection", "x-remove", "cf-ray", "x-forwarded-host", "x-pontia-user"])
      expect(request.headers.has(name)).toBe(false);
    const { payload } = await jwtVerify(
      request.headers.get("authorization")!.slice(7),
      pair.publicKey,
      { audience: target, typ: "pontia-webhook+jwt" },
    );
    expect(payload.hook_id).toBe(hook_id);
    expect(payload.device_id).toBe(deviceId);
    expect(payload.exp! - payload.iat!).toBe(60);
  }
  for (const [count, size] of [
    [65, 1],
    [1, 8193],
    [4, 8192],
  ]) {
    const extra = Object.fromEntries(
      Array.from({ length: count }, (_, i) => ["test-" + i, "a".repeat(size)]),
    );
    expect((await send(extra)).status).toBe(431);
  }
  expect(calls).toHaveLength(0);
  expect((await send()).status).toBe(503);
  await verify(calls[0]);
  target = v7();
  origin = "https://second.example.com";
  await database.db.insert(edges).values({
    id: target,
    userId: "owner",
    name: "Other",
    tunnelUrl: "wss://second.example.com/tunnel",
    serviceCredentialHash: "unused",
  });
  await database.db.update(devices).set({ edgeId: target });
  expect((await send()).status).toBe(202);
  await verify(calls[1]);
  expect((await send()).status).toBe(502);
  expect((await issue({ action: "delete", hook_id })).status).toBe(200);
  expect((await send()).status).toBe(404);
  expect(calls).toHaveLength(3);
});
