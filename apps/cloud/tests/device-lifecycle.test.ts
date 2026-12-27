import { beforeEach, expect, test } from "bun:test";
import { issueLogin } from "../src/lib/server/auth/jwt";
import { sha256Base64url } from "@pontia/cloud-auth";
import { authSessions, devices, edges, users } from "@pontia/cloud-db/schema";
import { DELETE } from "../src/routes/api/remote/devices/[device_id]/+server";
import { actions } from "../src/routes/settings/devices/+page.server";
import { testDatabase } from "./database";

const database = testDatabase();
const userId = Bun.randomUUIDv7();
const deviceId = Bun.randomUUIDv7();
const sessionId = Bun.randomUUIDv7();
const secret = "A".repeat(43);

beforeEach(async () => {
  const edgeId = Bun.randomUUIDv7();
  await database.db.insert(users).values({ id: userId });
  await database.db.insert(edges).values({
    id: edgeId,
    userId,
    name: "Edge",
    tunnelUrl: "wss://edge.example/tunnel",
    serviceCredentialHash: "hash",
  });
  await database.db
    .insert(devices)
    .values({ id: deviceId, userId, edgeId, handle: "office", name: "Office" });
});

async function apiDelete(principal = userId) {
  await database.db.insert(authSessions).values({
    id: sessionId,
    userId: principal,
    kind: "cli",
    tokenHash: await sha256Base64url(secret),
  });
  return DELETE({
    params: { device_id: deviceId },
    platform: { env: { DB: database.binding } },
    request: new Request(`https://pontia.dev/api/remote/devices/${deviceId}`, {
      method: "DELETE",
      headers: { authorization: `Bearer ptr_v1_${sessionId}_${secret}` },
    }),
  } as unknown as Parameters<typeof DELETE>[0]);
}

async function settingsDelete() {
  await database.db
    .insert(authSessions)
    .values({ id: sessionId, userId, kind: "browser", expiresAt: "2099-01-01T00:00:00Z" });
  const login = await issueLogin(database.db, sessionId, secret);
  const body = new FormData();
  body.set("device_id", deviceId);
  return actions.removeDevice({
    cookies: { get: () => login.token },
    platform: { env: { DB: database.binding, JWT_SECRET: secret } },
    request: new Request("https://pontia.dev/settings/devices?/removeDevice", {
      method: "POST",
      body,
    }),
  } as unknown as Parameters<typeof actions.removeDevice>[0]);
}

test.each(["API", "settings"] as const)("%s removes the owned device", async (entry) => {
  if (entry === "API") expect((await apiDelete()).status).toBe(204);
  else expect(await settingsDelete()).toEqual({ success: "device_removed" });

  expect(await database.db.select().from(devices)).toEqual([]);
});

test("non-owner removal returns a conflict and retains the device", async () => {
  const otherUser = Bun.randomUUIDv7();
  await database.db.insert(users).values({ id: otherUser });
  expect((await apiDelete(otherUser)).status).toBe(409);
  expect(await database.db.select().from(devices)).toHaveLength(1);
});
