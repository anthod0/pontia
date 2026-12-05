import { teamFilesPrefix, avatarPrefix } from "@pontia/cowork-contract/constants";
import { fail, type Env } from "../types";

export function markDeleted(sql: SqlStorage, user: string) {
  const { owner_user_id } = sql
    .exec<{ owner_user_id: string }>("SELECT owner_user_id FROM team_meta")
    .one();
  if (owner_user_id !== user) fail("forbidden");
  const { team_id } = sql
    .exec<{ team_id: string }>("UPDATE team_meta SET status='deleted' RETURNING team_id")
    .one();
  return team_id;
}
export async function destroyTeam(storage: DurableObjectStorage, env: Env, teamId: string) {
  let cursor: string | undefined;
  do {
    const page = await env.PUBLIC_FILES.list({ prefix: avatarPrefix(teamId), cursor });
    if (page.objects.length)
      await env.PUBLIC_FILES.delete(page.objects.map((object) => object.key));
    cursor = page.truncated ? page.cursor : undefined;
  } while (cursor);
  const prefix = teamFilesPrefix(teamId);
  await env.DB.prepare(
    "INSERT OR IGNORE INTO cowork_storage_cleanup_queue(id,team_id,target_kind,target_path) VALUES(?,?,'prefix',?)",
  )
    .bind(teamId, teamId, prefix)
    .run();
  // All directory projections reference teams with ON DELETE CASCADE.
  await env.DB.prepare("DELETE FROM teams WHERE id=?").bind(teamId).run();
  for (let i = 0; i < 2; i++) {
    const page = await env.COWORK_FILES.list({ prefix, limit: 1000 });
    if (page.objects.length) await env.COWORK_FILES.delete(page.objects.map((obj) => obj.key));
    if (!page.truncated) break;
    if (i === 1) return false;
  }
  await env.DB.prepare("DELETE FROM cowork_storage_cleanup_queue WHERE id=?").bind(teamId).run();
  await storage.deleteAll();
  await storage.deleteAlarm();
  return true;
}
