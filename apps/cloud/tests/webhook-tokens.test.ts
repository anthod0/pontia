import { beforeEach, expect, test } from "bun:test";
import { sha256Base64url } from "@pontia/cloud-auth";
import { authSessions, devices, edges, users } from "@pontia/cloud-db/schema";
import { base64url, generateKeyPair, jwtVerify } from "jose";
import { v7 } from "uuid";
import { POST } from "../src/routes/api/remote/devices/[device_id]/webhook-tokens/+server";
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
  const request = new Request(`https://example.com/api/remote/devices/${deviceId}/webhook-tokens`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify(body),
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

test("only the CLI owner can issue a webhook token", async () => {
  await expectError(await issue({ hook_id }, "invalid"), 401, "invalid_credentials");
  await database.db.update(devices).set({ userId: "other" });
  await expectError(await issue({ hook_id }), 404, "device_not_found");
});

test("rejects noncanonical hooks and noninteger TTLs", async () => {
  for (const body of [
    {},
    { hook_id: hook_id.toUpperCase() },
    { hook_id: "00000000-0000-0000-0000-000000000000" },
    { hook_id, ttl_sec: null },
    { hook_id, ttl_sec: 1.5 },
    { hook_id, ttl_sec: "7200" },
  ]) {
    await expectError(await issue(body), 400, "invalid_request");
  }
});

test("issues verified routing URLs with default, clamped and custom lifetimes", async () => {
  for (const [ttl_sec, expected] of [
    [undefined, 31536000],
    [-1, 3600],
    [7200, 7200],
    [31536001, 31536000],
  ] as const) {
    const start = Math.floor(Date.now() / 1000);
    const response = await issue({ hook_id, ttl_sec });
    expect(response.status).toBe(200);
    const body = (await response.json()) as Record<string, string>;
    const { payload } = await jwtVerify(body.token, pair.publicKey, {
      audience: edgeId,
      typ: "pontia-webhook+jwt",
      algorithms: ["EdDSA"],
    });
    expect(payload.device_id).toBe(deviceId);
    expect(payload.hook_id).toBe(hook_id);
    expect(payload.exp!).toBeGreaterThanOrEqual(start + expected);
    expect(payload.exp!).toBeLessThanOrEqual(Math.floor(Date.now() / 1000) + expected);
    expect(body).toEqual({
      token: body.token,
      edge_id: edgeId,
      edge_origin: "https://edge.example.com",
      hook_url: `https://edge.example.com/hooks/${body.token}`,
      bearer_url: "https://edge.example.com/hooks",
      expires_at: new Date(payload.exp! * 1000).toISOString(),
    });
  }
});

test("rejects unavailable signing keys and unusable edge origins", async () => {
  await expectError(await issue({ hook_id }, credential, ""), 503, "service_unavailable");
  await database.db.update(edges).set({ tunnelUrl: "wss://edge.example.com/other" });
  await expectError(await issue({ hook_id }), 409, "edge_unavailable");
});

test("limits repeated issuance even when hook IDs change", async () => {
  for (let i = 0; i < 20; i++) expect((await issue({ hook_id: v7() })).status).toBe(200);
  await expectError(await issue({ hook_id }), 429, "rate_limited");
});
