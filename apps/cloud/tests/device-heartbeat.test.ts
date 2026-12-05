import { beforeEach, expect, test } from "bun:test";
import { eq } from "drizzle-orm";
import { sha256Base64url } from "../src/lib/server/crypto";
import {
  authSessions,
  devices,
  edges,
  teamBotBindings,
  teams,
  users,
} from "../src/lib/server/db/schema";
import { POST } from "../src/routes/api/remote/cowork/devices/[device_id]/heartbeat/+server";
import { testDatabase } from "./database";

const database = testDatabase();
const sessionId = "0195e7d1-1b22-7c33-9d44-123456789abc";
const secret = "A".repeat(43);
const token = `ptr_v1_${sessionId}_${secret}`;

beforeEach(async () => {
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
  expect((await database.db.select().from(devices)).every((d) => d.lastHeartbeatAt === null)).toBe(
    true,
  );
});

test("renews the device timestamp and requests fast reports only for active team bindings", async () => {
  const db = database.db;
  const lastSeenAt = new Date(Date.now() - 60_000).toISOString();
  await db.update(authSessions).set({ lastSeenAt });
  for (const status of ["unbound", "archived", "active"] as const) {
    if (status === "archived") {
      await db.insert(teams).values({
        id: "team",
        ownerUserId: "owner",
        slug: "team",
        name: "team",
        doObjectId: "do",
        status,
        syncSeq: 1,
      });
      await db.insert(teamBotBindings).values({
        teamId: "team",
        teamBotId: "bot",
        ownerUserId: "owner",
        deviceId: "owner",
        localBotId: "local",
        botName: "bot",
      });
      await db.insert(teams).values({
        id: "second",
        ownerUserId: "owner",
        slug: "second",
        name: "second",
        doObjectId: "do2",
        status,
        syncSeq: 1,
      });
      await db.insert(teamBotBindings).values([
        {
          teamId: "second",
          teamBotId: "duplicate",
          ownerUserId: "owner",
          deviceId: "owner",
          localBotId: "local",
          botName: "bot",
        },
        {
          teamId: "second",
          teamBotId: "another",
          ownerUserId: "owner",
          deviceId: "owner",
          localBotId: "second-local",
          botName: "second",
        },
        {
          teamId: "second",
          teamBotId: "foreign",
          ownerUserId: "other",
          deviceId: "other",
          localBotId: "other-bot",
          botName: "other",
        },
      ]);
    }
    if (status === "active") await db.update(teams).set({ status });
    await db.update(devices).set({ lastHeartbeatAt: null });
    const start = Date.now();
    const response = await post("owner");
    expect(response.status).toBe(200);
    const { bound_local_bot_ids, ...heartbeatSettings } = (await response.json()) as {
      bound_local_bot_ids: string[];
    };
    expect(bound_local_bot_ids.sort()).toEqual(
      status === "unbound" ? [] : ["local", "second-local"],
    );
    expect(heartbeatSettings).toEqual({
      active: status === "active",
      heartbeat_secs: status === "active" ? 60 : 300,
      lease_ttl_secs: 180,
    });
    const device = await db.select().from(devices).where(eq(devices.id, "owner")).get();
    const heartbeat = Date.parse(device!.lastHeartbeatAt!);
    expect(heartbeat).toBeGreaterThanOrEqual(start);
    expect(heartbeat).toBeLessThanOrEqual(Date.now());
  }
  expect((await db.select().from(authSessions).get())?.lastSeenAt).toBe(lastSeenAt);
});

test("rate-limited heartbeats leave the device timestamp untouched", async () => {
  const response = await post("owner", token, "US", false);
  expect(response.status).toBe(429);
  expect((await response.json()) as Record<string, unknown>).toEqual({ error: "rate_limited" });
  expect((await database.db.select().from(devices)).every((d) => d.lastHeartbeatAt === null)).toBe(
    true,
  );
});
