import { beforeEach, expect, mock, test } from "bun:test";
import { issueLogin } from "../src/lib/server/auth/jwt";
import { sha256Base64url } from "@pontia/cloud-auth";
import {
  authSessions,
  coworkDeviceUnbindQueue,
  devices,
  edges,
  teamBotBindings,
  teams,
  users,
} from "@pontia/cloud-db/schema";
import { deleteUserDevice } from "../src/lib/server/remote-access/device-lifecycle";
import { DELETE } from "../src/routes/api/remote/devices/[device_id]/+server";
import { actions } from "../src/routes/settings/devices/+page.server";
import { testDatabase } from "./database";

const database = testDatabase();
const userId = Bun.randomUUIDv7();
const deviceId = Bun.randomUUIDv7();
const sessionId = Bun.randomUUIDv7();
const secret = "A".repeat(43);
type CoworkService = App.Platform["env"]["COWORK_SERVICE"];

beforeEach(async () => {
  const edgeId = Bun.randomUUIDv7();
  await database.db.delete(coworkDeviceUnbindQueue);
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
  for (const [id, status] of [
    ["alpha", "active"],
    ["beta", "active"],
    ["archived", "archived"],
    ["deleted", "deleted"],
  ] as const) {
    await database.db.insert(teams).values({
      id,
      ownerUserId: userId,
      slug: id,
      name: id,
      doObjectId: `do-${id}`,
      status,
      syncSeq: 1,
    });
  }
  await database.db.insert(teamBotBindings).values(
    ["alpha", "alpha", "beta", "archived", "deleted"].map((teamId, index) => ({
      teamId,
      teamBotId: `bot-${index}`,
      ownerUserId: userId,
      deviceId,
      localBotId: `local-${index}`,
      botName: "Bot",
    })),
  );
});

function service(
  notifyTeamsDeviceRemoved: CoworkService["notifyTeamsDeviceRemoved"],
): CoworkService {
  return {
    notifyTeamsDeviceRemoved,
    heartbeat: async () => ({ status: 404, error: "not_found" }),
    updateDeviceBotStatus: async () => ({ status: 404 }),
    updateDeviceBotMetadata: async () => ({ status: 404 }),
    deleteDeviceBot: async () => ({ status: 404 }),
    createReturnUploadGrants: async () => ({ status: 404, error: "not_found" }),
    requestContext: async () => ({ status: 404, error: "not_found" }),
    publishReturn: async () => ({ status: 404, error: "not_found" }),
  };
}

async function apiDelete(cowork: CoworkService, principal = userId) {
  await database.db.insert(authSessions).values({
    id: sessionId,
    userId: principal,
    kind: "cli",
    tokenHash: await sha256Base64url(secret),
  });
  return DELETE({
    params: { device_id: deviceId },
    platform: { env: { DB: database.binding, COWORK_SERVICE: cowork } },
    request: new Request(`https://pontia.dev/api/remote/devices/${deviceId}`, {
      method: "DELETE",
      headers: { authorization: `Bearer ptr_v1_${sessionId}_${secret}` },
    }),
  } as unknown as Parameters<typeof DELETE>[0]);
}

async function settingsDelete(cowork: CoworkService) {
  await database.db
    .insert(authSessions)
    .values({ id: sessionId, userId, kind: "browser", expiresAt: "2099-01-01T00:00:00Z" });
  const login = await issueLogin(database.db, sessionId, secret);
  const body = new FormData();
  body.set("device_id", deviceId);
  return actions.removeDevice({
    cookies: { get: () => login.token },
    platform: { env: { DB: database.binding, COWORK_SERVICE: cowork, JWT_SECRET: secret } },
    request: new Request("https://pontia.dev/settings/devices?/removeDevice", {
      method: "POST",
      body,
    }),
  } as unknown as Parameters<typeof actions.removeDevice>[0]);
}

test.each(["API", "settings"] as const)(
  "%s removal notifies Cowork after cascade and retires the queued removal",
  async (entry) => {
    let bindingCountAtNotification: number | undefined;
    const notify = mock<CoworkService["notifyTeamsDeviceRemoved"]>(async () => {
      bindingCountAtNotification = (await database.db.select().from(teamBotBindings)).length;
      return { failedTeamIds: [] };
    });
    const cowork = service(notify);
    if (entry === "API") expect((await apiDelete(cowork)).status).toBe(204);
    else expect(await settingsDelete(cowork)).toEqual({ success: "device_removed" });

    expect(notify).toHaveBeenCalledTimes(1);
    const [input] = notify.mock.calls[0];
    expect(input).toEqual({ deviceId, userId });
    expect(await database.db.select().from(coworkDeviceUnbindQueue)).toEqual([]);
    expect(bindingCountAtNotification).toBe(0);
  },
);

test("non-owner removal returns a conflict and retains bindings without notifying", async () => {
  const otherUser = Bun.randomUUIDv7();
  await database.db.insert(users).values({ id: otherUser });
  const notify = mock(async () => ({ failedTeamIds: [] }));
  expect((await apiDelete(service(notify), otherUser)).status).toBe(409);
  expect(notify).not.toHaveBeenCalled();
  expect(await database.db.select().from(teamBotBindings)).toHaveLength(5);
});

test("RPC failure leaves the device deleted", async () => {
  const notify = mock(async () => {
    throw new Error("Cowork unavailable");
  });
  expect(await deleteUserDevice(database.db, userId, deviceId, service(notify))).toEqual({
    status: "deleted",
  });
  expect(await database.db.select().from(coworkDeviceUnbindQueue)).toEqual([{ deviceId, userId }]);
  expect(notify).toHaveBeenCalledTimes(1);
  expect(await database.db.select().from(devices)).toEqual([]);
  expect(await database.db.select().from(teamBotBindings)).toEqual([]);
});

test("partial notification leaves the removal queued", async () => {
  const cowork = service(async () => ({ failedTeamIds: ["beta"] }));
  expect(await deleteUserDevice(database.db, userId, deviceId, cowork)).toEqual({
    status: "deleted",
  });
  expect(await database.db.select().from(coworkDeviceUnbindQueue)).toEqual([{ deviceId, userId }]);
});
