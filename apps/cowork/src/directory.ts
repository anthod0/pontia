import { base64url } from "jose";
import { v7 } from "uuid";
import { fail, type Actor, type Env } from "./types";

export async function hashCode(raw: string) {
  return base64url.encode(
    new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(raw))),
  );
}
function stub(env: Env, object: string | null) {
  if (!object) fail("not_found");
  return env.TEAM_DO.get(env.TEAM_DO.idFromString(object));
}
export async function team(env: Env, tid: string) {
  return stub(
    env,
    await env.DB.prepare(
      "SELECT do_object_id FROM teams WHERE (id=? OR slug=?) AND status='active' ORDER BY (id=?) DESC LIMIT 1",
    )
      .bind(tid, tid, tid)
      .first<string>("do_object_id"),
  );
}
export async function invitation(env: Env, raw: string) {
  const hash = await hashCode(raw);
  const object = await env.DB.prepare(
    "SELECT do_object_id FROM team_invite_routes JOIN teams ON teams.id=team_id WHERE code_hash=? AND status='active'",
  )
    .bind(hash)
    .first<string>("do_object_id");
  return { hash, client: stub(env, object) };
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
        "INSERT INTO teams(id,name,slug,owner_user_id,do_object_id,status,sync_seq) VALUES(?,?,?,?,?,'active',0) ON CONFLICT(slug) DO NOTHING",
      )
        .bind(id, input.name, slug, actor.userId, object.toString())
        .run();
      if (result.meta.changes) break;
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
export async function listTeams(db: D1Database, user: string) {
  return (
    await db
      .prepare(`SELECT t.id,t.name,t.slug,t.member_count,m.role,m.last_channel_id,m.pending_inbox_count,m.in_progress_inbox_count,m.completed_inbox_count
 FROM team_memberships m JOIN teams t ON t.id=m.team_id WHERE m.user_id=? AND m.status='active' AND t.status='active' ORDER BY m.last_visited_at DESC,m.joined_at DESC,t.id`)
      .bind(user)
      .all()
  ).results;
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
 WHERE i.owner_user_id=? AND m.status='active' ${filters.map(([column]) => " AND i." + column + "=?").join("")} ORDER BY i.created_at DESC,i.request_id`)
      .bind(user, ...filters.map(([, v]) => v))
      .all()
  ).results;
}
export async function requestTeam(env: Env, rid: string) {
  return stub(
    env,
    await env.DB.prepare(
      "SELECT do_object_id FROM cowork_inbox_index i JOIN teams t ON t.id=i.team_id WHERE request_id=? AND t.status='active'",
    )
      .bind(rid)
      .first<string>("do_object_id"),
  );
}
