import { expect, test } from "bun:test";
import { base64url, jwtVerify } from "jose";
import { eq } from "drizzle-orm";
import { devices, edges, users } from "@pontia/cloud-db/schema";
import { connectDashboardDevice } from "../src/lib/server/remote-access/device-connect";
import { verifyDeviceKeyProof } from "../src/lib/server/remote-access/device-key-proof";
import { issuePreviewToken } from "../src/lib/server/remote-access/preview-token";
import { testDatabase } from "./database";

const database = testDatabase();
const deviceId = "0195e7c1-1b22-7c33-9d44-123456789abc";
const handle = "office-device";

function bytes(value: ArrayBuffer): Uint8Array {
  return new Uint8Array(value);
}

async function capabilityKeys() {
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  return {
    privateKey: base64url.encode(bytes(await crypto.subtle.exportKey("pkcs8", pair.privateKey))),
    publicKey: pair.publicKey,
  };
}

async function seedDevice(publicKey: string) {
  await database.db.insert(users).values({ id: "user-owner" });
  await database.db.insert(edges).values({
    id: "0195e7b9-91c2-73d4-a560-2f78b90c1234",
    userId: "user-owner",
    name: "Tokyo",
    tunnelUrl: "wss://heady-cross.edge.pontia.dev/tunnel",
    previewLabel: "heady-cross",
    serviceCredentialHash: "hash",
  });
  await database.db.insert(devices).values({
    id: deviceId,
    userId: "user-owner",
    edgeId: "0195e7b9-91c2-73d4-a560-2f78b90c1234",
    handle,
    name: "Office",
    e2ePublicKey: publicKey,
    e2eKeyVersion: 3,
  });
}

test("capability is signed for the owned device and browser key with a 60 second window", async () => {
  const keys = await capabilityKeys();
  const devicePublic = base64url.encode(new Uint8Array(32).fill(7));
  const browserPublic = base64url.encode(new Uint8Array(32).fill(9));
  await seedDevice(devicePublic);

  const result = await connectDashboardDevice(
    database.db,
    "user-owner",
    handle,
    browserPublic,
    keys.privateKey,
    new Date("2026-01-01T00:00:00.000Z"),
  );
  if (!result || !("capability" in result)) throw new Error("missing handshake capability");
  const capability = base64url.decode(result.capability);
  expect(capability).toHaveLength(169);
  expect(Array.from(capability.slice(25, 57))).toEqual(Array.from(base64url.decode(browserPublic)));
  const view = new DataView(capability.buffer, capability.byteOffset, capability.byteLength);
  expect(Number(view.getBigUint64(97)) - Number(view.getBigUint64(89))).toBe(60);
  const label = new TextEncoder().encode("pontia-e2e-capability-v1\0");
  const signed = new Uint8Array(label.length + 105);
  signed.set(label);
  signed.set(capability.slice(0, 105), label.length);
  expect(await crypto.subtle.verify("Ed25519", keys.publicKey, capability.slice(105), signed)).toBe(
    true,
  );
  expect(
    await connectDashboardDevice(database.db, "user-other", handle, browserPublic, keys.privateKey),
  ).toBeNull();
});

test("registration proof requires possession of the submitted X25519 private key", async () => {
  const cloud = await crypto.subtle.generateKey("X25519", true, ["deriveBits"]);
  const device = await crypto.subtle.generateKey("X25519", true, ["deriveBits"]);
  const devicePublic = bytes(await crypto.subtle.exportKey("raw", device.publicKey));
  const cloudPublic = await crypto.subtle.importKey(
    "raw",
    await crypto.subtle.exportKey("raw", cloud.publicKey),
    "X25519",
    false,
    [],
  );
  const shared = await crypto.subtle.deriveBits(
    { name: "X25519", public: cloudPublic },
    device.privateKey,
    256,
  );
  const hkdf = await crypto.subtle.importKey("raw", shared, "HKDF", false, ["deriveKey"]);
  const key = await crypto.subtle.deriveKey(
    {
      name: "HKDF",
      hash: "SHA-256",
      salt: new ArrayBuffer(0),
      info: new TextEncoder().encode("pontia-device-key-registration-v1\0"),
    },
    hkdf,
    { name: "HMAC", hash: "SHA-256", length: 256 },
    false,
    ["sign"],
  );
  const id = new TextEncoder().encode(deviceId);
  const message = new Uint8Array(id.length + 1 + 8 + 32);
  message.set(id);
  new DataView(message.buffer).setBigUint64(id.length + 1, 4n);
  message.set(devicePublic, id.length + 9);
  const proof = bytes(await crypto.subtle.sign("HMAC", key, message));
  const cloudPrivate = base64url.encode(
    bytes(await crypto.subtle.exportKey("pkcs8", cloud.privateKey)),
  );

  expect(
    await verifyDeviceKeyProof(
      deviceId,
      4,
      base64url.encode(devicePublic),
      base64url.encode(proof),
      cloudPrivate,
    ),
  ).toBe(true);
  expect(
    await verifyDeviceKeyProof(
      deviceId,
      5,
      base64url.encode(devicePublic),
      base64url.encode(proof),
      cloudPrivate,
    ),
  ).toBe(false);
});

test("a self-hosted edge on its own domain receives connections but no previews", async () => {
  const keys = await capabilityKeys();
  await database.db.insert(users).values({ id: "user-owner" });
  await database.db.insert(edges).values({
    id: "0195e7b9-91c2-73d4-a560-2f78b90c1235",
    userId: "user-owner",
    name: "relay.example.com",
    tunnelUrl: "wss://relay.example.com:8443/tunnel",
    serviceCredentialHash: "hash",
    previewEnabled: 1,
  });
  await database.db.insert(devices).values({
    id: deviceId,
    userId: "user-owner",
    edgeId: "0195e7b9-91c2-73d4-a560-2f78b90c1235",
    handle,
    name: "Office",
    e2ePublicKey: base64url.encode(new Uint8Array(32).fill(7)),
    e2eKeyVersion: 3,
  });

  const access = await connectDashboardDevice(
    database.db,
    "user-owner",
    handle,
    null,
    keys.privateKey,
  );
  expect(access?.edge_api_origin).toBe("https://relay.example.com:8443");
  const env = {
    PREVIEW_ZONE: "pontia.run",
    E2E_CAPABILITY_SIGNING_KEY: keys.privateKey,
  } as unknown as App.Platform["env"];
  expect(await issuePreviewToken(database.db, "user-owner", handle, 5173, env)).toEqual({
    status: 409,
    body: { error: "edge_preview_unavailable" },
  });
});

test("a managed preview token keeps its origin and audience after moving the tunnel", async () => {
  const keys = await capabilityKeys();
  await seedDevice(base64url.encode(new Uint8Array(32).fill(7)));
  const env = {
    PREVIEW_ZONE: "pontia.run",
    E2E_CAPABILITY_SIGNING_KEY: keys.privateKey,
  } as App.Platform["env"];
  for (const host of ["heady-cross.edge.pontia.dev", "cn-north-2.pontia.cn"]) {
    await database.db
      .update(edges)
      .set({ tunnelUrl: `wss://${host}:18443/tunnel`, previewEnabled: 1 });
    const result = await issuePreviewToken(database.db, "user-owner", handle, 5173, env);
    expect(result.status).toBe(200);
    expect(result.body.preview_origin).toBe(
      `https://5173-${deviceId.replaceAll("-", "")}.heady-cross.pontia.run:18443`,
    );
    const { payload } = await jwtVerify(result.body.token!, keys.publicKey, {
      audience: "0195e7b9-91c2-73d4-a560-2f78b90c1234",
      subject: "user-owner",
    });
    expect(payload.preview_host).toBeUndefined();
    expect(payload).toMatchObject({ purpose: "localhost_preview", did: deviceId, port: 5173 });
  }
});

test("custom preview hostname takes precedence over the managed label", async () => {
  const keys = await capabilityKeys();
  await seedDevice(base64url.encode(new Uint8Array(32).fill(7)));
  await database.db
    .update(edges)
    .set({ previewEnabled: 1, previewBaseHostname: "preview.team.example.com" });
  const result = await issuePreviewToken(database.db, "user-owner", handle, 5173, {
    PREVIEW_ZONE: "pontia.run",
    E2E_CAPABILITY_SIGNING_KEY: keys.privateKey,
  } as App.Platform["env"]);
  expect(result.body.preview_origin).toBe(
    `https://5173-${deviceId.replaceAll("-", "")}.preview.team.example.com`,
  );
});

test("owned private IP edges receive edge-port preview tokens", async () => {
  const keys = await capabilityKeys();
  await seedDevice(base64url.encode(new Uint8Array(32).fill(7)));
  const env = {
    PREVIEW_ZONE: "pontia.run",
    E2E_CAPABILITY_SIGNING_KEY: keys.privateKey,
  } as unknown as App.Platform["env"];

  for (const [tunnelUrl, edgeApiOrigin] of [
    ["wss://8.8.8.8/tunnel", "https://8.8.8.8"],
    ["wss://[2606:4700:4700::1111]:8443/tunnel", "https://[2606:4700:4700::1111]:8443"],
  ]) {
    await database.db.update(edges).set({ tunnelUrl }).where(eq(edges.userId, "user-owner"));
    const result = await issuePreviewToken(database.db, "user-owner", handle, 5173, env);
    expect(result.status).toBe(200);
    expect(result.body).toMatchObject({
      mode: "edge_port",
      edge_api_origin: edgeApiOrigin,
      expires_at: expect.any(Number),
      token: expect.any(String),
    });
  }

  await database.db
    .update(edges)
    .set({ accessScope: "public" })
    .where(eq(edges.userId, "user-owner"));
  expect(await issuePreviewToken(database.db, "user-owner", handle, 5173, env)).toEqual({
    status: 409,
    body: { error: "edge_preview_unavailable" },
  });
});

test("DO Relay origins are stable, signed and isolated independently of the tunnel port", async () => {
  const keys = await capabilityKeys();
  await seedDevice(base64url.encode(new Uint8Array(32).fill(7)));
  await database.db.update(edges).set({
    previewEnabled: 1,
    previewBaseHostname: "pontia.run",
    tunnelUrl: "wss://edge.example.com:18443/tunnel",
  });
  const edge = "0195e7b9-91c2-73d4-a560-2f78b90c1234";
  const env = {
    E2E_CAPABILITY_SIGNING_KEY: keys.privateKey,
  } as App.Platform["env"];
  const issue = async (port: number) =>
    (await issuePreviewToken(database.db, "user-owner", handle, port, env)).body;
  const result = await issue(5173);
  expect(result.preview_origin).toMatch(/^https:\/\/[a-z0-9]{1,63}\.pontia\.run$/);
  expect((await issue(5173)).preview_origin).toBe(result.preview_origin);
  expect((await issue(5174)).preview_origin).not.toBe(result.preview_origin);
  const { payload } = await jwtVerify(result.token!, keys.publicKey, { audience: edge });
  expect(payload.preview_host).toBe(new URL(result.preview_origin!).host);
});
