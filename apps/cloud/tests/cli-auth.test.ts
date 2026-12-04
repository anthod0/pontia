import { expect, test } from "bun:test";
import { eq } from "drizzle-orm";
import { base64url } from "jose";
import { authenticateCliCredential } from "../src/lib/server/auth/cli";
import { sha256Base64url } from "../src/lib/server/crypto";
import { authSessions, users } from "../src/lib/server/db/schema";
import { testDatabase } from "./database";

const database = testDatabase();
const sessionId = "0195e7b2-3f45-7a61-8c20-1d34a56b7890";
const secret = base64url.encode(new Uint8Array(32).fill(7));

test("CLI credential authentication records only valid use", async () => {
  const initial = "2026-01-01T00:00:00.000Z";
  const usedAt = new Date("2026-01-02T00:00:00.000Z");
  await database.db.insert(users).values({ id: "user-cli" });
  await database.db.insert(authSessions).values({
    id: sessionId,
    userId: "user-cli",
    kind: "cli",
    expiresAt: null,
    tokenHash: await sha256Base64url(secret),
    lastSeenAt: initial,
  });

  expect(
    await authenticateCliCredential(database.db, `ptr_v1_${sessionId}_${secret}`, usedAt),
  ).toEqual({
    userId: "user-cli",
    sessionId,
  });
  expect(
    await authenticateCliCredential(
      database.db,
      `ptr_v1_${sessionId}_${base64url.encode(new Uint8Array(32).fill(8))}`,
      new Date("2026-01-03T00:00:00.000Z"),
    ),
  ).toBeNull();
  expect(
    await database.db
      .select({ lastSeenAt: authSessions.lastSeenAt })
      .from(authSessions)
      .where(eq(authSessions.id, sessionId))
      .get(),
  ).toEqual({ lastSeenAt: usedAt.toISOString() });
});

test("CLI credentials with no expiry remain valid in the future", async () => {
  await database.db.insert(users).values({ id: "user-cli" });
  await database.db.insert(authSessions).values({
    id: sessionId,
    userId: "user-cli",
    kind: "cli",
    expiresAt: null,
    tokenHash: await sha256Base64url(secret),
  });

  expect(
    await authenticateCliCredential(
      database.db,
      `ptr_v1_${sessionId}_${secret}`,
      new Date("2099-01-01T00:00:00.000Z"),
    ),
  ).toEqual({ userId: "user-cli", sessionId });
});

for (const { name, expiresAt, valid } of [
  { name: "before expiry", expiresAt: "2030-01-01T00:00:00.001Z", valid: true },
  { name: "at expiry", expiresAt: "2030-01-01T00:00:00.000Z", valid: false },
  { name: "after expiry", expiresAt: "2029-12-31T23:59:59.999Z", valid: false },
]) {
  test(`CLI credential authentication ${name}`, async () => {
    await database.db.insert(users).values({ id: "user-cli" });
    await database.db.insert(authSessions).values({
      id: sessionId,
      userId: "user-cli",
      kind: "cli",
      expiresAt,
      tokenHash: await sha256Base64url(secret),
    });

    const principal = await authenticateCliCredential(
      database.db,
      `ptr_v1_${sessionId}_${secret}`,
      new Date("2030-01-01T00:00:00.000Z"),
    );
    expect(principal).toEqual(valid ? { userId: "user-cli", sessionId } : null);
  });
}

test("CLI credential parser rejects other kinds and non-canonical tokens", async () => {
  await database.db.insert(users).values({ id: "user-browser" });
  await database.db.insert(authSessions).values({
    id: sessionId,
    userId: "user-browser",
    kind: "browser",
    tokenHash: await sha256Base64url(secret),
  });

  for (const credential of [
    `ptr_v1_${sessionId}_${secret}`,
    `ptr_v2_${sessionId}_${secret}`,
    `ptr_v1_not-a-uuid_${secret}`,
    `ptr_v1_${sessionId}_${secret}=`,
    `ptr_v1_${sessionId}_${secret}_extra`,
  ]) {
    expect(await authenticateCliCredential(database.db, credential)).toBeNull();
  }
});

test("throttled authentication records first use and refreshes at the interval boundary", async () => {
  await database.db.insert(users).values({ id: "user-cli" });
  await database.db.insert(authSessions).values({
    id: sessionId,
    userId: "user-cli",
    kind: "cli",
    tokenHash: await sha256Base64url(secret),
  });
  for (const [now, recorded] of [
    [1000, 1000],
    [1999, 1000],
    [2000, 2000],
  ] as const) {
    expect(
      await authenticateCliCredential(
        database.db,
        `ptr_v1_${sessionId}_${secret}`,
        new Date(now),
        1000,
      ),
    ).toEqual({ userId: "user-cli", sessionId });
    expect((await database.db.select().from(authSessions).get())?.lastSeenAt).toBe(
      new Date(recorded).toISOString(),
    );
  }
  expect(
    await authenticateCliCredential(
      database.db,
      `ptr_v1_${sessionId}_${"A".repeat(43)}`,
      new Date(2001),
      1000,
    ),
  ).toBeNull();
});
