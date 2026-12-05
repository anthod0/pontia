import { base64url } from "jose";
import { v7 } from "uuid";
import {
  fail,
  type Actor,
  type DeviceBot,
  type DeviceBotChange,
  type DeviceUnbindInput,
  type Env,
} from "./types";

export async function hashCode(raw: string) {
  return base64url.encode(
    new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(raw))),
  );
}
function stub(env: Env, object: string | null) {
  if (!object) fail("not_found");
  return env.TEAM_DO.get(env.TEAM_DO.idFromString(object));
}
const DEFAULT_STORAGE_QUOTA = 10 * 1024 ** 3;
export async function team(
  env: Env,
  tid: string,
  { includeArchived = false, member }: { includeArchived?: boolean; member?: string } = {},
) {
  const row = await env.DB.prepare(
    `SELECT t.storage_quota_bytes,t.do_object_id,t.allow_permanent_invites,m.user_id AS member_id
     FROM teams t LEFT JOIN team_memberships m ON m.team_id=t.id AND m.user_id=? AND m.status='active'
     WHERE (t.id=? OR t.slug=?) AND (t.status='active' OR (? AND t.status='archived'))
     ORDER BY (t.id=?) DESC LIMIT 1`,
  )
    .bind(member ?? null, tid, tid, Number(includeArchived), tid)
    .first<{
      member_id: string | null;
      do_object_id: string;
      allow_permanent_invites: number;
      storage_quota_bytes: number | null;
    }>();
  if (!row) fail("not_found");
  if (member && !row.member_id) fail("forbidden");
  return {
    quota: row.storage_quota_bytes ?? DEFAULT_STORAGE_QUOTA,
    client: stub(env, row.do_object_id),
    allowPermanentInvites: row.allow_permanent_invites === 1,
  };
}
const DEFAULT_MAX_TEAM_MEMBERS = 20;

export async function invitation(env: Env, raw: string) {
  const hash = await hashCode(raw);
  const row = await env.DB.prepare(
    "SELECT do_object_id,max_members FROM team_invite_routes JOIN teams ON teams.id=team_id WHERE code_hash=? AND status='active'",
  )
    .bind(hash)
    .first<{ do_object_id: string; max_members: number | null }>();
  if (!row) fail("not_found");
  const limit = row.max_members;
  const maxMembers =
    limit !== null && Number.isInteger(limit) && limit > 0 ? limit : DEFAULT_MAX_TEAM_MEMBERS;
  return { hash, client: stub(env, row.do_object_id), maxMembers };
}
const MAX_OWNED_TEAMS = 3;
const ownedTeamCount = "SELECT count(*) FROM teams WHERE owner_user_id=? AND status='active'";

export async function assertOwnershipCapacity(db: D1Database, userId: string) {
  const atLimit = await db
    .prepare(`SELECT (${ownedTeamCount}) >= ? AS at_limit`)
    .bind(userId, MAX_OWNED_TEAMS)
    .first<number>("at_limit");
  if (atLimit) fail("team_limit_reached");
}

export async function createTeam(env: Env, actor: Actor, input: { name: string; slug?: string }) {
  const id = v7(),
    object = env.TEAM_DO.idFromName(id);
  let base =
    input.slug ??
    input.name
      .toLowerCase()
      .replace(/[^a-z0-9-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 48);
  if (base.length < 3) base = "team";
  let slug = base;
  for (;;) {
    if (!["new", "join", "inbox", "settings"].includes(slug)) {
      const result = await env.DB.prepare(
        `INSERT INTO teams(id,name,slug,owner_user_id,do_object_id,status,sync_seq)
         SELECT ?,?,?,?,?,'active',0 WHERE (${ownedTeamCount}) < ?
         ON CONFLICT(slug) DO NOTHING`,
      )
        .bind(id, input.name, slug, actor.userId, object.toString(), actor.userId, MAX_OWNED_TEAMS)
        .run();
      if (result.meta.changes) break;
      await assertOwnershipCapacity(env.DB, actor.userId);
    }
    slug = base.slice(0, 39) + "-" + crypto.randomUUID().slice(0, 8);
  }
  try {
    return await env.TEAM_DO.get(object).initialize(actor, id, input.name, slug);
  } catch (error) {
    // A failed RPC response may follow a successful SQLite commit.
    const created = await env.TEAM_DO.get(object).creationResult();
    if (created) return created;
    await env.DB.prepare("DELETE FROM teams WHERE id=? AND sync_seq=0").bind(id).run();
    throw error;
  }
}
const activeTeams = `FROM team_memberships m JOIN teams t ON t.id=m.team_id
 WHERE m.user_id=? AND m.status='active' AND t.status='active'`;
function teamList(db: D1Database, user: string, teamId?: string) {
  return db
    .prepare(`SELECT t.id,t.name,t.slug,t.description,t.avatar_url,t.member_count,t.allow_permanent_invites,m.role,m.last_channel_id,
    m.pending_inbox_count,m.in_progress_inbox_count,m.completed_inbox_count,m.unread_attention_count
    ${activeTeams} ${teamId ? "AND m.team_id=?" : ""}
    ORDER BY m.last_visited_at DESC,m.joined_at DESC,t.id`)
    .bind(user, ...(teamId ? [teamId] : []));
}
function teamInfo(row: Record<string, unknown>): Record<string, unknown> {
  return { ...row, allow_permanent_invites: row.allow_permanent_invites === 1 };
}
export async function listTeams(db: D1Database, user: string) {
  return (await teamList(db, user).all()).results.map(teamInfo);
}

export async function getInboxSummary(
  db: D1Database,
  userId: string,
  opts: { team_id?: string; current_device_id?: string; current_bot_id?: string },
) {
  const scope = `IN (SELECT m.team_id ${activeTeams} ${opts.team_id ? "AND m.team_id=?" : ""})`;
  const params = [userId, userId, ...(opts.team_id ? [opts.team_id] : [])];
  const [teams, inbox, attention] = await db.batch<Record<string, unknown>>([
    teamList(db, userId, opts.team_id),
    db
      .prepare(`SELECT * FROM cowork_inbox_index WHERE owner_user_id=? AND team_id ${scope}
      AND status IN ('pending','delivered') ORDER BY
      (status='pending' AND target_local_bot_id IS ? AND (? IS NULL OR target_device_id=?)) DESC,created_at DESC,request_id`)
      .bind(
        ...params,
        opts.current_bot_id ?? null,
        opts.current_device_id ?? null,
        opts.current_device_id ?? null,
      ),
    db
      .prepare(
        `SELECT * FROM cowork_attention_index WHERE user_id=? AND team_id ${scope} ORDER BY created_at DESC,id`,
      )
      .bind(...params),
  ]);
  const total = (column: string) =>
    teams.results.reduce((sum, row) => sum + Number(row[column]), 0);
  return {
    teams: teams.results.map(teamInfo),
    pending_items: inbox.results.filter((row) => row.status === "pending"),
    in_progress_items: inbox.results.filter((row) => row.status === "delivered"),
    attention_items: attention.results,
    completed_count: total("completed_inbox_count"),
    total_pending_count: total("pending_inbox_count"),
    total_unread_attention_count: total("unread_attention_count"),
  };
}

export async function getInboxItemDetail(db: D1Database, userId: string, requestId: string) {
  return db
    .prepare(
      `SELECT * FROM cowork_inbox_index WHERE request_id=? AND owner_user_id=? AND team_id IN (SELECT m.team_id ${activeTeams})`,
    )
    .bind(requestId, userId, userId)
    .first();
}

export async function deviceOwnedByUser(
  db: D1Database,
  deviceId: string,
  userId: string,
): Promise<boolean> {
  return (
    (await db
      .prepare("SELECT 1 FROM devices WHERE id=? AND user_id=?")
      .bind(deviceId, userId)
      .first()) !== null
  );
}

export async function fanOutDeviceBot(env: Env, bot: DeviceBot, change: DeviceBotChange) {
  if (!(await env.COWORK_RATE_LIMIT.limit({ key: bot.userId })).success)
    return { status: 429, error: "rate_limited" };
  const targets = await env.DB.prepare(
    `SELECT t.do_object_id FROM team_bot_bindings b JOIN teams t ON t.id=b.team_id
     WHERE b.owner_user_id=? AND b.device_id=? AND b.local_bot_id=? AND t.status='active'`,
  )
    .bind(bot.userId, bot.deviceId, bot.localBotId)
    .all<{ do_object_id: string }>();
  const results = await Promise.allSettled(
    targets.results.map(async (target) =>
      stub(env, target.do_object_id).applyDeviceBotChange(bot, change),
    ),
  );
  return results.some((result) => result.status === "rejected")
    ? { status: 503, error: "cowork_unavailable" }
    : { status: 200 };
}

export async function notifyTeamsDeviceRemoved(env: Env, input: DeviceUnbindInput) {
  const results = await Promise.allSettled(
    input.targets.map(async ({ doObjectId }) => {
      const client = stub(env, doObjectId) as ReturnType<typeof stub> & {
        unbindDeviceBots(deviceId: string, userId: string): Promise<unknown>;
      };
      await client.unbindDeviceBots(input.deviceId, input.userId);
    }),
  );
  return {
    failedTeamIds: input.targets
      .filter((_, i) => results[i].status === "rejected")
      .map((target) => target.teamId),
  };
}

export async function listInbox(
  db: D1Database,
  user: string,
  filter: Partial<
    Record<"team_id" | "status" | "target_device_id" | "target_local_bot_id", string>
  >,
) {
  const filters = Object.entries(filter);
  return (
    await db
      .prepare(`SELECT i.* FROM cowork_inbox_index i JOIN team_memberships m ON m.team_id=i.team_id AND m.user_id=i.owner_user_id
 JOIN teams t ON t.id=i.team_id AND t.status='active'
 WHERE i.owner_user_id=? AND m.status='active' ${filters.map(([column]) => " AND i." + column + "=?").join("")} ORDER BY i.created_at DESC,i.request_id`)
      .bind(user, ...filters.map(([, v]) => v))
      .all()
  ).results;
}
export async function requestTeam(env: Env, rid: string) {
  const row = await env.DB.prepare(
    "SELECT do_object_id,storage_quota_bytes FROM cowork_inbox_index i JOIN teams t ON t.id=i.team_id WHERE request_id=? AND t.status='active'",
  )
    .bind(rid)
    .first<{ do_object_id: string; storage_quota_bytes: number | null }>();
  if (!row) fail("not_found");
  return {
    client: stub(env, row.do_object_id),
    quota: row.storage_quota_bytes ?? DEFAULT_STORAGE_QUOTA,
  };
}
