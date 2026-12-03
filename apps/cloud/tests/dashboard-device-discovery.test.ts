import { expect, test } from "bun:test";
import type { RequestEvent } from "@sveltejs/kit";
import { jwtVerify } from "jose";
import { eq } from "drizzle-orm";
import { issueLogin } from "../src/lib/server/auth/jwt";
import { authSessions, devices, edges, users } from "../src/lib/server/db/schema";
import { edgeApiOrigin } from "../src/lib/server/edge-network";
import { updateRegisteredDevice } from "../src/lib/server/remote-access/registration";
import {
  GET as listDevices,
  OPTIONS as listDevicesOptions,
} from "../src/routes/api/dashboard/devices/+server";
import {
  POST as connect,
  OPTIONS as connectOptions,
} from "../src/routes/api/dashboard/devices/[device_handle]/connect/+server";
import { GET as authMe } from "../src/routes/api/auth/me/+server";
import { GET as profile, OPTIONS as profileOptions } from "../src/routes/api/dashboard/me/+server";
import { POST as preview } from "../src/routes/api/dashboard/devices/[device_handle]/preview-token/+server";
import { GET as registration } from "../src/routes/api/device/registration/+server";
import { testDatabase } from "./database";

const callListDevices = listDevices as unknown as (event: RequestEvent) => Promise<Response>;
const callListDevicesOptions = listDevicesOptions as unknown as (
  event: RequestEvent,
) => Promise<Response>;
const callConnect = connect as unknown as (event: RequestEvent) => Promise<Response>;
const callConnectOptions = connectOptions as unknown as (event: RequestEvent) => Promise<Response>;
const callPreview = preview as unknown as (event: RequestEvent) => Promise<Response>;
const callProfile = profile as unknown as (event: RequestEvent) => Promise<Response>;
const callProfileOptions = profileOptions as unknown as (event: RequestEvent) => Promise<Response>;

const database = testDatabase();
const dashboardOrigin = "https://app.pontia.dev";
const cloudOrigin = "https://pontia.dev";
const jwtSecret = "dashboard-discovery-signing-key-at-least-32-bytes";
const ownerId = "0195e7d1-1b22-7c33-9d44-123456789abc";
const otherId = "0195e7d2-1b22-7c33-9d44-123456789abc";
const sessionId = "0195e7d3-1b22-7c33-9d44-123456789abc";
const ownerDeviceId = "0195e7d4-1b22-7c33-9d44-123456789abc";
const browserPublicKey = "CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk";
const signingKeys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
const signingKey = Buffer.from(
  await crypto.subtle.exportKey("pkcs8", signingKeys.privateKey),
).toString("base64url");

function event(
  path: string,
  options: {
    method?: string;
    origin?: string;
    token?: string;
    body?: unknown;
    database?: D1Database;
  } = {},
): RequestEvent {
  const url = new URL(path, cloudOrigin);
  const method = options.method ?? (url.pathname.endsWith("/connect") ? "POST" : "GET");
  return {
    url,
    params: { device_handle: url.pathname.split("/").at(-2) },
    request: new Request(url, {
      method,
      headers: {
        ...(options.origin ? { Origin: options.origin } : {}),
        "Content-Type": "application/json",
      },
      body:
        method === "POST"
          ? JSON.stringify(options.body ?? { browser_public_key: browserPublicKey })
          : undefined,
    }),
    platform: {
      env: {
        DB: options.database ?? database.binding,
        JWT_SECRET: jwtSecret,
        AUTH_ORIGIN: cloudOrigin,
        PREVIEW_ZONE: "pontia.run",
        E2E_CAPABILITY_SIGNING_KEY: signingKey,
      },
    },
    cookies: { get: (name: string) => (name === "__Host-_at" ? options.token : undefined) },
  } as unknown as RequestEvent;
}

function countQueries(matcher: RegExp): { binding: D1Database; count: () => number } {
  let count = 0;
  const binding = new Proxy(database.binding, {
    get(target, property) {
      if (property === "prepare") {
        return (query: string) => {
          if (matcher.test(query)) count++;
          return target.prepare(query);
        };
      }
      const value = Reflect.get(target, property);
      return typeof value === "function" ? value.bind(target) : value;
    },
  });
  return { binding, count: () => count };
}

async function seedDashboardFixtureAndLogin() {
  await database.db.insert(users).values([{ id: ownerId }, { id: otherId }]);
  await database.db.insert(authSessions).values([
    {
      id: sessionId,
      userId: ownerId,
      kind: "browser",
      expiresAt: new Date(Date.now() + 86_400_000).toISOString(),
    },
    {
      id: "0195e7d8-1b22-7c33-9d44-123456789abc",
      userId: ownerId,
      kind: "cli",
      expiresAt: null,
    },
  ]);
  await database.db.insert(edges).values([
    {
      id: "0195e7e1-1b22-7c33-9d44-123456789abc",
      userId: ownerId,
      name: "Owner edge",
      tunnelUrl: "wss://brave-atlas.edge.pontia.dev/tunnel",
      previewLabel: "brave-atlas",
      serviceCredentialHash: "owner-hash",
    },
    {
      id: "0195e7e2-1b22-7c33-9d44-123456789abc",
      userId: otherId,
      name: "Other edge",
      tunnelUrl: "wss://calm-arthur.edge.pontia.dev/tunnel",
      previewLabel: "calm-arthur",
      serviceCredentialHash: "other-hash",
    },
  ]);
  await database.db.insert(devices).values([
    {
      id: ownerDeviceId,
      userId: ownerId,
      edgeId: "0195e7e1-1b22-7c33-9d44-123456789abc",
      handle: "office-mac",
      name: "Office Mac",
      e2ePublicKey: browserPublicKey,
      e2eKeyVersion: 1,
    },
    {
      id: "0195e7d5-1b22-7c33-9d44-123456789abc",
      userId: otherId,
      edgeId: "0195e7e2-1b22-7c33-9d44-123456789abc",
      handle: "other-device",
      name: "Other device",
    },
  ]);
  return (await issueLogin(database.db, sessionId, jwtSecret)).token;
}

function expectCredentialedCors(response: Response) {
  expect(response.headers.get("access-control-allow-origin")).toBe(dashboardOrigin);
  expect(response.headers.get("access-control-allow-credentials")).toBe("true");
  expect(response.headers.get("vary")).toBe("Origin");
}

test("derives only canonical Pontia edge API origins", () => {
  expect(edgeApiOrigin("wss://brave-atlas.edge.pontia.dev/tunnel")).toBe(
    "https://brave-atlas.edge.pontia.dev",
  );
  expect(edgeApiOrigin("wss://registered-name.edge.pontia.dev/tunnel")).toBe(
    "https://registered-name.edge.pontia.dev",
  );
  expect(edgeApiOrigin("wss://brave-atlas.edge.pontia.dev:8443/tunnel")).toBe(
    "https://brave-atlas.edge.pontia.dev:8443",
  );
  for (const tunnelUrl of [
    "ws://brave-atlas.edge.pontia.dev/tunnel",
    "wss://brave-atlas.edge.pontia.dev:25/tunnel",
    "wss://brave-atlas.edge.pontia.dev/tunnel?target=x",
    "wss://-invalid.edge.pontia.dev/tunnel",
    "wss://brave-atlas.edge.pontia.dev/tunnel/",
  ]) {
    expect(edgeApiOrigin(tunnelUrl)).toBeNull();
  }
});

test("lists only the authenticated user's minimal stateless device records", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const cliSessionQueries = countQueries(/auth_sessions/);
  const response = await callListDevices(
    event("/api/dashboard/devices", {
      origin: dashboardOrigin,
      token,
      database: cliSessionQueries.binding,
    }),
  );
  expect(response.status).toBe(200);
  expect((await response.json()) as unknown).toEqual({
    user_id: ownerId,
    has_active_cli_session: false,
    devices: [
      {
        device_handle: "office-mac",
        device_id: ownerDeviceId,
        edge_id: "0195e7e1-1b22-7c33-9d44-123456789abc",
        name: "Office Mac",
      },
    ],
  });
  expect(cliSessionQueries.count()).toBe(0);
  expectCredentialedCors(response);
});

test("reports an active CLI session only for users without devices", async () => {
  await database.db.insert(users).values([{ id: ownerId }, { id: otherId }]);
  await database.db.insert(authSessions).values([
    {
      id: sessionId,
      userId: ownerId,
      kind: "browser",
      expiresAt: new Date(Date.now() + 86_400_000).toISOString(),
    },
    {
      id: "0195e7d6-1b22-7c33-9d44-123456789abc",
      userId: ownerId,
      kind: "cli",
      expiresAt: null,
    },
    {
      id: "0195e7d7-1b22-7c33-9d44-123456789abc",
      userId: otherId,
      kind: "cli",
      expiresAt: new Date(Date.now() + 86_400_000).toISOString(),
    },
  ]);
  const token = (await issueLogin(database.db, sessionId, jwtSecret)).token;

  const response = await callListDevices(
    event("/api/dashboard/devices", { origin: dashboardOrigin, token }),
  );

  expect(response.status).toBe(200);
  expect((await response.json()) as unknown).toEqual({
    user_id: ownerId,
    has_active_cli_session: true,
    devices: [],
  });
});

test("ignores expired CLI sessions when listing an empty device account", async () => {
  await database.db.insert(users).values({ id: ownerId });
  await database.db.insert(authSessions).values([
    {
      id: sessionId,
      userId: ownerId,
      kind: "browser",
      expiresAt: new Date(Date.now() + 86_400_000).toISOString(),
    },
    {
      id: "0195e7d6-1b22-7c33-9d44-123456789abc",
      userId: ownerId,
      kind: "cli",
      expiresAt: new Date(Date.now() - 1).toISOString(),
    },
  ]);
  const token = (await issueLogin(database.db, sessionId, jwtSecret)).token;

  const response = await callListDevices(
    event("/api/dashboard/devices", { origin: dashboardOrigin, token }),
  );

  expect(response.status).toBe(200);
  expect((await response.json()) as unknown).toEqual({
    user_id: ownerId,
    has_active_cli_session: false,
    devices: [],
  });
});

test("approval polling matches the owner, initializing device and registration time", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const approved = Date.parse("2026-11-01T10:00:00Z");
  const get = registration as unknown as (event: RequestEvent) => Promise<Response>;
  const poll = (id: string, at: number, credential?: string) =>
    get(
      event(`/api/device/registration?init_device=${id}&approved_at=${at}`, { token: credential }),
    );
  await database.db
    .update(devices)
    .set({ createdAt: new Date(approved + 1).toISOString() })
    .where(eq(devices.id, ownerDeviceId));
  expect((await poll(ownerDeviceId, approved)).status).toBe(401);
  expect((await (await poll(ownerDeviceId, approved + 2, token)).json()) as unknown).toEqual({
    handle: null,
  });
  expect((await (await poll(otherId, approved, token)).json()) as unknown).toEqual({
    handle: null,
  });
  expect(
    (await (await poll("0195e7d5-1b22-7c33-9d44-123456789abc", 1, token)).json()) as unknown,
  ).toEqual({
    handle: null,
  });
  expect((await (await poll(ownerDeviceId, approved, token)).json()) as unknown).toEqual({
    handle: "office-mac",
  });
});

test("returns the authenticated user's current profile to the Public Dashboard", async () => {
  const token = await seedDashboardFixtureAndLogin();
  await database.db
    .update(users)
    .set({ displayName: "Ada", avatarUrl: "https://avatars.example/ada.png" })
    .where(eq(users.id, ownerId));
  const response = await callProfile(
    event("/api/dashboard/me", { origin: dashboardOrigin, token }),
  );
  expect(response.status).toBe(200);
  expect((await response.json()) as unknown).toEqual({
    display_name: "Ada",
    avatar_url: "https://avatars.example/ada.png",
  });
  expectCredentialedCors(response);
});

test("profile requires the Public Dashboard origin and a login", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const foreign = await callProfile(
    event("/api/dashboard/me", { origin: "https://attacker.example", token }),
  );
  expect(foreign.status).toBe(403);
  expect(foreign.headers.get("access-control-allow-origin")).toBeNull();
  const anonymous = await callProfile(event("/api/dashboard/me", { origin: dashboardOrigin }));
  expect(anonymous.status).toBe(401);
  expectCredentialedCors(anonymous);
  const preflight = await callProfileOptions(
    event("/api/dashboard/me", { method: "OPTIONS", origin: dashboardOrigin }),
  );
  expect(preflight.status).toBe(204);
  expectCredentialedCors(preflight);
});

test("accepts an issued access JWT without reading its browser session", async () => {
  const token = await seedDashboardFixtureAndLogin();
  await database.db.delete(authSessions).where(eq(authSessions.id, sessionId));
  const response = await callListDevices(
    event("/api/dashboard/devices", { origin: dashboardOrigin, token }),
  );
  expect(response.status).toBe(200);
});

test("connect returns trusted routing and browser-bound signed authorization without request overrides", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const response = await callConnect(
    event(
      "/api/dashboard/devices/office-mac/connect?device_id=attacker&edge_api_origin=https://attacker.example",
      { origin: dashboardOrigin, token },
    ),
  );
  expect(response.status).toBe(200);
  const body = (await response.json()) as Record<string, unknown>;
  expect(body).toEqual({
    user_id: ownerId,
    device_handle: "office-mac",
    device_id: ownerDeviceId,
    edge_api_origin: "https://brave-atlas.edge.pontia.dev",
    device_public_key: browserPublicKey,
    device_key_version: 1,
    capability: expect.any(String),
    admission_token: expect.any(String),
    refresh_at: expect.any(Number),
  });
  const renewal = await callConnect(
    event("/api/dashboard/devices/office-mac/connect", {
      origin: dashboardOrigin,
      token,
      body: {},
    }),
  );
  const renewed = (await renewal.json()) as Record<string, unknown>;
  expect(renewed).not.toHaveProperty("capability");
  for (const access of [body, renewed]) {
    const { payload } = await jwtVerify(access.admission_token as string, signingKeys.publicKey, {
      algorithms: ["EdDSA"],
      audience: "0195e7e1-1b22-7c33-9d44-123456789abc",
    });
    expect(payload).toMatchObject({ user_id: ownerId, device_id: ownerDeviceId });
    expect(payload.exp! - payload.iat!).toBe(4 * 3600);
    expect(access.refresh_at).toBe((payload.iat! + 2 * 3600) * 1000);
  }
  const capability = Buffer.from(body.capability as string, "base64url");
  const signed = Buffer.concat([
    Buffer.from("pontia-e2e-capability-v1\0"),
    capability.subarray(0, 105),
  ]);
  expect(
    await crypto.subtle.verify("Ed25519", signingKeys.publicKey, capability.subarray(105), signed),
  ).toBe(true);
  expect(capability.subarray(25, 57).toString("base64url")).toBe(browserPublicKey);
  expect(response.headers.get("cache-control")).toBe("no-store");
  expectCredentialedCors(response);
});

test("editing a handle immediately moves Dashboard discovery to the new URL", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const updated = await updateRegisteredDevice(database.db, ownerId, ownerDeviceId, {
    handle: "studio-mac",
  });
  expect(updated.status).toBe("updated");

  const current = await callConnect(
    event("/api/dashboard/devices/studio-mac/connect", { origin: dashboardOrigin, token }),
  );
  const previous = await callConnect(
    event("/api/dashboard/devices/office-mac/connect", { origin: dashboardOrigin, token }),
  );

  expect(current.status).toBe(200);
  expect(previous.status).toBe(404);
});

test("connect does not reveal another user's handle", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const other = await callConnect(
    event("/api/dashboard/devices/other-device/connect", { origin: dashboardOrigin, token }),
  );
  const missing = await callConnect(
    event("/api/dashboard/devices/missing-device/connect", { origin: dashboardOrigin, token }),
  );
  expect(other.status).toBe(404);
  expect(missing.status).toBe(404);
  expect(await other.json()).toEqual(await missing.json());
});

test("connection and preview tokens follow the current edge access scope", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const edgeId = "0195e7e2-1b22-7c33-9d44-123456789abc";
  await database.db
    .update(edges)
    .set({ accessScope: "public", previewEnabled: 1 })
    .where(eq(edges.id, edgeId));
  await database.db.insert(devices).values({
    id: "0195e7d6-1b22-7c33-9d44-123456789abc",
    userId: ownerId,
    edgeId,
    handle: "public-edge-device",
    name: "Public edge device",
    e2ePublicKey: Buffer.alloc(32, 7).toString("base64url"),
    e2eKeyVersion: 1,
  });
  const connectRequest = () =>
    callConnect(
      event("/api/dashboard/devices/public-edge-device/connect", {
        origin: dashboardOrigin,
        token,
      }),
    );
  const previewRequest = () =>
    callPreview(
      event("/api/dashboard/devices/public-edge-device/preview-token", {
        method: "POST",
        origin: dashboardOrigin,
        token,
        body: { port: 5173 },
      }),
    );
  const connected = await connectRequest();
  expect(connected.status).toBe(200);
  expect(await connected.json()).toMatchObject({
    edge_api_origin: "https://calm-arthur.edge.pontia.dev",
  });
  expect((await previewRequest()).status).toBe(200);

  await database.db.update(edges).set({ accessScope: "private" }).where(eq(edges.id, edgeId));
  expect((await connectRequest()).status).toBe(404);
  expect((await previewRequest()).status).toBe(404);
});

test("connect rejects invalid tunnel URLs", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const edgeId = "0195e7e3-1b22-7c33-9d44-123456789abc";
  await database.db.insert(edges).values({
    id: edgeId,
    userId: ownerId,
    name: "Invalid edge",
    tunnelUrl: "wss://127.0.0.1/tunnel",
    serviceCredentialHash: "invalid-hash",
  });
  await database.db.insert(devices).values({
    id: "0195e7d6-1b22-7c33-9d44-123456789abc",
    userId: ownerId,
    edgeId,
    handle: "invalid-edge",
    name: "Invalid edge",
    e2ePublicKey: Buffer.alloc(32, 8).toString("base64url"),
    e2eKeyVersion: 1,
  });
  const response = await callConnect(
    event("/api/dashboard/devices/invalid-edge/connect", { origin: dashboardOrigin, token }),
  );
  expect(response.status).toBe(404);
});

test("connect rejects malformed browser keys and extra request fields", async () => {
  const token = await seedDashboardFixtureAndLogin();
  for (const [body, status] of [
    [{ browser_public_key: 12 }, 400],
    [{ browser_public_key: "invalid" }, 400],
    [{ browser_public_key: `${browserPublicKey}=` }, 400],
    [{ browser_public_key: browserPublicKey, device_id: ownerDeviceId }, 400],
  ] as const) {
    const response = await callConnect(
      event("/api/dashboard/devices/office-mac/connect", {
        origin: dashboardOrigin,
        token,
        body,
      }),
    );
    expect(response.status).toBe(status);
  }
});

test("connect refuses a device without an E2E key", async () => {
  const token = await seedDashboardFixtureAndLogin();
  await database.db
    .update(devices)
    .set({ e2ePublicKey: null, e2eKeyVersion: 0 })
    .where(eq(devices.id, ownerDeviceId));
  const response = await callConnect(
    event("/api/dashboard/devices/office-mac/connect", { origin: dashboardOrigin, token }),
  );
  expect(response.status).toBe(404);
});

test("device listing and connect enforce authenticated credentialed Dashboard CORS", async () => {
  const token = await seedDashboardFixtureAndLogin();
  for (const [path, get, options] of [
    ["/api/dashboard/devices", callListDevices, callListDevicesOptions],
    ["/api/dashboard/devices/office-mac/connect", callConnect, callConnectOptions],
  ] as const) {
    const unauthenticated = await get(event(path, { origin: dashboardOrigin }));
    expect(unauthenticated.status).toBe(401);
    expectCredentialedCors(unauthenticated);

    const denied = await get(event(path, { origin: "https://evil.example", token }));
    expect(denied.status).toBe(403);
    expect(denied.headers.get("access-control-allow-origin")).toBeNull();
    expect(denied.headers.get("vary")).toBe("Origin");

    const preflight = await options(event(path, { method: "OPTIONS", origin: dashboardOrigin }));
    expect(preflight.status).toBe(204);
    expectCredentialedCors(preflight);
  }
});

test("connect and renewal do not require writable ticket storage", async () => {
  const token = await seedDashboardFixtureAndLogin();
  await database.binding.exec(
    "CREATE TRIGGER reject_ticket BEFORE INSERT ON edge_tickets BEGIN SELECT RAISE(ABORT, 'unavailable'); END",
  );
  try {
    for (const body of [{ browser_public_key: browserPublicKey }, {}]) {
      const response = await callConnect(
        event("/api/dashboard/devices/office-mac/connect", {
          origin: dashboardOrigin,
          token,
          body,
        }),
      );
      expect(response.status).toBe(200);
      expect(await response.json()).toHaveProperty("admission_token");
    }
  } finally {
    await database.binding.exec("DROP TRIGGER reject_ticket");
  }
});

test("preview tokens bind a dashboard login to its ready device, edge, and port for four hours", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const request = (body: unknown, handle = "office-mac", origin = dashboardOrigin) =>
    callPreview(
      event(`/api/dashboard/devices/${handle}/preview-token`, {
        method: "POST",
        origin,
        token,
        body,
      }),
    );
  expect((await request({ port: 5173 })).status).toBe(409);
  expect((await request({ port: 5173 }, "other-device")).status).toBe(404);
  expect((await request({ port: 5173 }, "office-mac", "https://pontia.dev")).status).toBe(403);
  for (const body of [
    { port: 22 },
    { port: "5173" },
    { port: 65536 },
    { port: 0 },
    { port: 1.5 },
    { port: 5173, device: "other" },
  ])
    expect((await request(body)).status).toBe(400);
  await database.db
    .update(edges)
    .set({ previewEnabled: 1, tunnelUrl: "wss://brave-atlas.edge.pontia.dev:8443/tunnel" })
    .where(eq(edges.userId, ownerId));
  const response = await request({ port: 5173 });
  expect(response.status).toBe(200);
  expect(response.headers.get("cache-control")).toBe("no-store");
  const result = (await response.json()) as {
    preview_origin: string;
    expires_at: number;
    token: string;
  };
  expect(result.preview_origin).toBe(
    "https://5173-0195e7d41b227c339d44123456789abc.brave-atlas.pontia.run:8443",
  );
  const { payload, protectedHeader } = await jwtVerify(result.token, signingKeys.publicKey, {
    algorithms: ["EdDSA"],
    typ: "pontia-preview+jwt",
  });
  const fromPreview = await request({ port: 5173 }, "office-mac", result.preview_origin);
  expect(fromPreview.status).toBe(403);
  expect(fromPreview.headers.get("access-control-allow-origin")).toBeNull();
  expect(protectedHeader.typ).toBe("pontia-preview+jwt");
  expect(payload).toEqual({
    purpose: "localhost_preview",
    sub: ownerId,
    did: ownerDeviceId,
    aud: "0195e7e1-1b22-7c33-9d44-123456789abc",
    port: 5173,
    iat: result.expires_at - 14400,
    exp: result.expires_at,
  });
});

test("only the Dashboard origin can use a browser login at auth/me", async () => {
  const token = await seedDashboardFixtureAndLogin();
  const call = authMe as unknown as (event: RequestEvent) => Promise<Response>;
  const req = event("/api/auth/me", { origin: dashboardOrigin, token });
  req.request.headers.set("cf-ipcountry", "CN");
  const response = await call(req);
  expectCredentialedCors(response);
  expect(response.status).toBe(200);
  expect(await response.json()).toMatchObject({ id: ownerId, cowork_enabled: false });
  const denied = await call(event("/api/auth/me", { origin: "https://example.com", token }));
  expect(denied.status).toBe(401);
  expect(denied.headers.get("access-control-allow-origin")).toBeNull();
});
