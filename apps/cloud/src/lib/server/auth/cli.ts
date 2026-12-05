import { and, eq, gt, lte, isNull, or } from "drizzle-orm";
import { base64url } from "jose";
import { sha256Base64url } from "../crypto";
import { isUuidV7 } from "../uuid";
import type { Database } from "@pontia/cloud-db";
import { authSessions } from "@pontia/cloud-db/schema";

export type CliPrincipal = {
  userId: string;
  sessionId: string;
};

export async function hasActiveCliSession(
  db: Database,
  userId: string,
  now = new Date(),
): Promise<boolean> {
  const session = await db
    .select({ id: authSessions.id })
    .from(authSessions)
    .where(
      and(
        eq(authSessions.userId, userId),
        eq(authSessions.kind, "cli"),
        or(isNull(authSessions.expiresAt), gt(authSessions.expiresAt, now.toISOString())),
      ),
    )
    .limit(1)
    .get();
  return session !== undefined;
}

function parseCliCredential(credential: string) {
  const match = /^ptr_v1_([0-9a-f-]+)_([A-Za-z0-9_-]{43})$/.exec(credential);
  if (!match) return null;
  const [, sessionId, secret] = match;
  if (!isUuidV7(sessionId)) return null;
  try {
    const decoded = base64url.decode(secret);
    if (decoded.length !== 32 || base64url.encode(decoded) !== secret) return null;
  } catch {
    return null;
  }
  return { sessionId, secret };
}

export async function authenticateCliCredential(
  db: Database,
  credential: string,
  now = new Date(),
  lastSeenIntervalMs = 0,
): Promise<CliPrincipal | null> {
  const parsed = parseCliCredential(credential);
  if (!parsed) return null;
  const valid = and(
    eq(authSessions.id, parsed.sessionId),
    eq(authSessions.kind, "cli"),
    eq(authSessions.tokenHash, await sha256Base64url(parsed.secret)),
    or(isNull(authSessions.expiresAt), gt(authSessions.expiresAt, now.toISOString())),
  );
  const principal = { userId: authSessions.userId, sessionId: authSessions.id };
  const lastSeenAt = now.toISOString();
  if (lastSeenIntervalMs > 0) {
    const session = await db
      .select({ ...principal, lastSeenAt: authSessions.lastSeenAt })
      .from(authSessions)
      .where(valid)
      .get();
    if (!session) return null;
    const cutoff = new Date(now.getTime() - lastSeenIntervalMs).toISOString();
    if (session.lastSeenAt === null || session.lastSeenAt <= cutoff) {
      await db
        .update(authSessions)
        .set({ lastSeenAt })
        .where(
          and(valid, or(isNull(authSessions.lastSeenAt), lte(authSessions.lastSeenAt, cutoff))),
        );
    }
    return { userId: session.userId, sessionId: session.sessionId };
  }
  return (
    (await db.update(authSessions).set({ lastSeenAt }).where(valid).returning(principal).get()) ??
    null
  );
}
