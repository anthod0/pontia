import { PUT } from "../src/routes/api/remote/cowork/devices/[device_id]/bots/[local_bot_id]/status/+server";
import {
  PATCH,
  DELETE,
} from "../src/routes/api/remote/cowork/devices/[device_id]/bots/[local_bot_id]/+server";
import { POST as grants } from "../src/routes/api/remote/cowork/reply/upload-grants/+server";
import { beforeEach, expect, mock, test } from "bun:test";
import { sha256Base64url } from "../src/lib/server/crypto";
import { authSessions, devices, edges, users } from "../src/lib/server/db/schema";
import { remoteCowork } from "../src/lib/server/remote-cowork";
import { POST } from "../src/routes/api/remote/cowork/reply/+server";
import { testDatabase } from "./database";

type Publish = App.Platform["env"]["COWORK_SERVICE"]["publishReturn"];
const database = testDatabase();
const rateLimit = { limit: async () => ({ success: true }) };
const userId = "0195e7d0-1b22-7c33-9d44-123456789abc";
const sessionId = "0195e7d1-1b22-7c33-9d44-123456789abc";
const requestId = "0195e7d2-1b22-7c33-9d44-123456789abc";
const secret = "A".repeat(43);
const token = `ptr_v1_${sessionId}_${secret}`;
const reply = { request_id: requestId, body: "  reply\n" };
const published = { status: 200, id: "0195e7d3-1b22-7c33-9d44-123456789abc", seq: 3 } as const;

beforeEach(async () => {
  await database.db.insert(users).values({ id: userId });
  await database.db.insert(authSessions).values({
    id: sessionId,
    userId,
    kind: "cli",
    tokenHash: await sha256Base64url(secret),
  });
});

function post(body: string, publishReturn: Publish, credential: string | null = token) {
  return POST({
    request: new Request("https://pontia.dev/api/remote/cowork/reply", {
      method: "POST",
      headers: credential ? { authorization: `Bearer ${credential}` } : {},
      body,
    }),
    platform: {
      env: {
        DB: database.binding,
        REMOTE_COWORK_RATE_LIMIT: rateLimit,
        COWORK_SERVICE: { publishReturn },
      },
    },
  } as unknown as Parameters<typeof POST>[0]);
}

test("both CLI return routes apply the country gate before authentication", async () => {
  for (const [country, header, status] of [
    ["CN", "US", 404],
    [undefined, "cN", 404],
    ["US", "CN", 401],
  ] as const) {
    const event = {
      request: new Request("https://pontia.dev", {
        method: "POST",
        headers: { "cf-ipcountry": header },
      }),
      platform: {
        cf: { country },
        env: {
          DB: database.binding,
          REMOTE_COWORK_RATE_LIMIT: rateLimit,
        },
      },
    };
    expect((await POST(event as unknown as Parameters<typeof POST>[0])).status).toBe(status);
    expect((await grants(event as unknown as Parameters<typeof grants>[0])).status).toBe(status);
  }
});

test("rejects missing and invalid CLI credentials before parsing or forwarding", async () => {
  const publish = mock(async () => published);
  for (const credential of [null, "invalid"]) {
    const response = await post("{", publish, credential);
    expect(response.status).toBe(401);
    expect((await response.json()) as Record<string, unknown>).toEqual({
      error: "invalid_credentials",
    });
  }
  expect(publish).not.toHaveBeenCalled();
});

test("rejects malformed JSON and invalid reply fields before forwarding", async () => {
  const publish = mock(async () => published);
  for (const body of [
    "{",
    "null",
    "[]",
    JSON.stringify({ body: "reply" }),
    JSON.stringify({ ...reply, request_id: crypto.randomUUID() }),
    JSON.stringify({ request_id: requestId }),
    JSON.stringify({ ...reply, body: 42 }),
    JSON.stringify({ ...reply, body: "  " }),
    JSON.stringify({ ...reply, body: "x".repeat(16001) }),
  ]) {
    const response = await post(body, publish);
    expect(response.status).toBe(400);
    expect((await response.json()) as Record<string, unknown>).toEqual({ error: "invalid_input" });
  }
  expect(publish).not.toHaveBeenCalled();
});

test("publishes the original text as the authenticated user", async () => {
  const publish = mock<Publish>(async () => published);
  const response = await post(
    JSON.stringify({ ...reply, user_id: "spoofed", device_id: "unregistered" }),
    publish,
  );
  expect(response.status).toBe(200);
  expect((await response.json()) as Record<string, unknown>).toEqual({
    id: published.id,
    seq: 3,
  });
  expect(publish).toHaveBeenCalledWith({
    userId,
    requestId,
    body: reply.body,
  });
});

test("maps Cowork domain failures to CLI HTTP responses", async () => {
  for (const result of [
    { status: 400, error: "invalid_input" },
    { status: 401, error: "unauthorized" },
    { status: 403, error: "forbidden" },
    { status: 404, error: "not_found" },
    { status: 409, error: "invalid_state" },
    { status: 429, error: "rate_limited" },
  ] satisfies Awaited<ReturnType<Publish>>[]) {
    const response = await post(JSON.stringify(reply), async () => result);
    const { status, ...payload } = result;
    expect(response.status).toBe(status);
    expect((await response.json()) as Record<string, unknown>).toEqual(payload);
  }
});

test("returns 503 when the Cowork service call fails", async () => {
  const response = await post(JSON.stringify(reply), async () => {
    throw new Error("RPC failed");
  });
  expect(response.status).toBe(503);
  expect((await response.json()) as Record<string, unknown>).toEqual({
    error: "cowork_unavailable",
  });
});

test("attachment-only replies validate IDs and forward them with the authenticated identity", async () => {
  const publish = mock<Publish>(async () => published);
  for (const ids of [[crypto.randomUUID()], Array(11).fill(requestId), null]) {
    expect((await post(JSON.stringify({ ...reply, attachment_ids: ids }), publish)).status).toBe(
      400,
    );
  }
  expect(
    (
      await post(
        JSON.stringify({
          request_id: requestId,
          body: "",
          attachment_ids: [published.id.toUpperCase()],
        }),
        publish,
      )
    ).status,
  ).toBe(200);
  expect(publish).toHaveBeenCalledWith({
    userId,
    requestId,
    body: "",
    attachmentIds: [published.id],
  });
});

test("upload grants use CLI credentials and forward metadata under the authenticated user", async () => {
  const files = [
    { filename: "result.txt", size_bytes: 0, sha256: "0".repeat(64), content_type: "text/plain" },
  ];
  const createReturnUploadGrants = mock(async () => ({ status: 200, uploads: [] }));
  const call = (credential: string) =>
    grants({
      request: new Request("https://pontia.dev/api/remote/cowork/reply/upload-grants", {
        method: "POST",
        headers: { authorization: "Bearer " + credential },
        body: JSON.stringify({
          request_id: requestId.toUpperCase(),
          user_id: "spoofed",
          device_id: "unregistered",
          files,
        }),
      }),
      platform: {
        env: {
          DB: database.binding,
          REMOTE_COWORK_RATE_LIMIT: rateLimit,
          COWORK_SERVICE: { createReturnUploadGrants },
        },
      },
    } as unknown as Parameters<typeof grants>[0]);
  expect((await call("invalid")).status).toBe(401);
  expect(createReturnUploadGrants).not.toHaveBeenCalled();
  const response = await call(token);
  expect(response.status).toBe(200);
  expect((await response.json()) as Record<string, unknown>).toEqual({ uploads: [] });
  expect(createReturnUploadGrants).toHaveBeenCalledWith({ userId, requestId, files });
});

test("device-scoped Cowork requests forward only for the authenticated device owner", async () => {
  await database.db.insert(users).values({ id: "other" });
  await database.db.insert(edges).values({
    id: "edge",
    userId,
    name: "edge",
    tunnelUrl: "https://edge.test",
    serviceCredentialHash: "hash",
  });
  for (const owner of [userId, "other"]) {
    await database.db
      .insert(devices)
      .values({ id: owner, userId: owner, edgeId: "edge", name: "device", handle: "device" });
  }
  const forward = mock(async () => published);
  for (const deviceId of ["other", "missing", userId]) {
    const event = {
      request: new Request("https://pontia.dev", {
        method: "POST",
        headers: { authorization: "Bearer " + token },
        body: "{}",
      }),
      platform: {
        env: {
          DB: database.binding,
          REMOTE_COWORK_RATE_LIMIT: rateLimit,
        },
      },
    } as unknown as Parameters<typeof POST>[0];
    const response = await remoteCowork(event, forward, { deviceId });
    if (deviceId === userId) expect(response.status).toBe(200);
    else {
      expect(response.status).toBe(404);
      expect((await response.json()) as Record<string, unknown>).toEqual({ error: "not_found" });
    }
  }
  expect(forward).toHaveBeenCalledTimes(1);
});

test("Bot report routes authorize the device, validate patches and forward the path identity", async () => {
  const params = { device_id: userId, local_bot_id: "local" };
  await database.db.insert(edges).values({
    id: "edge",
    userId,
    name: "edge",
    tunnelUrl: "https://edge.test",
    serviceCredentialHash: "hash",
  });
  await database.db
    .insert(devices)
    .values({ id: userId, userId, edgeId: "edge", name: "device", handle: "device" });
  const ok = async () => ({ status: 200 });
  const service = {
    updateDeviceBotStatus: mock(ok),
    updateDeviceBotMetadata: mock(ok),
    deleteDeviceBot: mock(ok),
  };
  const handlers = { PUT, PATCH, DELETE };
  function call(method: keyof typeof handlers, body?: unknown, deviceId = userId, headers = {}) {
    const event = {
      params: { ...params, device_id: deviceId },
      platform: {
        env: {
          DB: database.binding,
          REMOTE_COWORK_RATE_LIMIT: rateLimit,
          COWORK_SERVICE: service,
        },
      },
      request: new Request("https://pontia.dev", {
        method,
        body: JSON.stringify(body),
        headers: { authorization: "Bearer " + token, ...headers },
      }),
    };
    return method === "PUT"
      ? PUT(event as unknown as Parameters<typeof PUT>[0])
      : handlers[method](event as unknown as Parameters<typeof PATCH>[0]);
  }
  for (const method of ["PUT", "PATCH", "DELETE"] as const) {
    expect((await call(method, undefined, userId, { "cf-ipcountry": "CN" })).status).toBe(404);
    expect(
      (await call(method, undefined, userId, { authorization: "Bearer invalid" })).status,
    ).toBe(401);
    expect((await call(method, undefined, "other")).status).toBe(404);
  }
  expect((await call("PUT", { work_status: "busy" })).status).toBe(400);
  for (const body of [{}, { description: 1 }, { display_name: " " }, { avatar_shape: null }])
    expect((await call("PATCH", body)).status).toBe(400);
  for (const work_status of ["idle", "processing", "offline"])
    expect((await call("PUT", { work_status, user_id: "spoof" })).status).toBe(200);
  const identity = { userId, deviceId: userId, localBotId: "local" };
  expect(service.updateDeviceBotStatus).toHaveBeenLastCalledWith({
    ...identity,
    workStatus: "offline",
  });
  expect(
    (
      await call("PATCH", {
        description: null,
        display_name: "Test",
        avatar_color: "blue",
        avatar_shape: "cloud",
      })
    ).status,
  ).toBe(200);
  expect(service.updateDeviceBotMetadata).toHaveBeenCalledWith({
    ...identity,
    description: null,
    displayName: "Test",
    avatarShape: "cloud",
    avatarColor: "blue",
  });
  expect((await call("DELETE")).status).toBe(200);
  expect(service.deleteDeviceBot).toHaveBeenCalledWith(identity);
});
