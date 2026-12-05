import { beforeEach, expect, mock, test } from "bun:test";
import { sha256Base64url } from "@pontia/cloud-auth";
import { authSessions, devices, edges, users } from "@pontia/cloud-db/schema";
import { POST } from "../src/routes/api/remote/cowork/devices/[device_id]/heartbeat/+server";
import { testDatabase } from "./database";

const database = testDatabase();
const sessionId = "0195e7d1-1b22-7c33-9d44-123456789abc";
const secret = "A".repeat(43);
const token = `ptr_v1_${sessionId}_${secret}`;

const heartbeat = mock(async () => ({
  status: 200,
  active: false,
  heartbeat_secs: 300,
  lease_ttl_secs: 180,
  bound_local_bot_ids: [],
}));

beforeEach(async () => {
  heartbeat.mockClear();
  const db = database.db;
  await db.insert(users).values([{ id: "owner" }, { id: "other" }]);
  await db.insert(authSessions).values({
    id: sessionId,
    userId: "owner",
    kind: "cli",
    tokenHash: await sha256Base64url(secret),
  });
  await db.insert(edges).values({
    id: "edge",
    userId: "owner",
    name: "edge",
    tunnelUrl: "https://edge.test",
    serviceCredentialHash: "hash",
  });
  for (const id of ["owner", "other"]) {
    await db
      .insert(devices)
      .values({ id, userId: id, handle: "device", name: "device", edgeId: "edge" });
  }
});

function post(deviceId: string, credential = token, country = "US", allowed = true) {
  return POST({
    params: { device_id: deviceId },
    request: new Request("https://pontia.dev", {
      method: "POST",
      headers: { authorization: "Bearer " + credential },
    }),
    platform: {
      cf: { country },
      env: {
        DB: database.binding,
        COWORK_SERVICE: { heartbeat },
        REMOTE_COWORK_RATE_LIMIT: { limit: async () => ({ success: allowed }) },
      },
    },
  } as unknown as Parameters<typeof POST>[0]);
}

test("country, credential and ownership checks protect heartbeat writes", async () => {
  expect((await post("owner", "invalid", "CN")).status).toBe(404);
  expect((await post("owner", "invalid")).status).toBe(401);
  expect((await post("other")).status).toBe(404);
  expect((await post("missing")).status).toBe(404);
  expect(heartbeat).not.toHaveBeenCalled();
});

test("forwards the authenticated device and throttles session activity writes", async () => {
  const lastSeenAt = new Date(Date.now() - 60_000).toISOString();
  await database.db.update(authSessions).set({ lastSeenAt });
  expect((await post("owner")).status).toBe(200);
  expect(heartbeat).toHaveBeenCalledWith({ deviceId: "owner", userId: "owner" });
  expect((await database.db.select().from(authSessions).get())?.lastSeenAt).toBe(lastSeenAt);
});

test("rate-limited heartbeats leave the device timestamp untouched", async () => {
  const response = await post("owner", token, "US", false);
  expect(response.status).toBe(429);
  expect((await response.json()) as Record<string, unknown>).toEqual({ error: "rate_limited" });
  expect(heartbeat).not.toHaveBeenCalled();
});
