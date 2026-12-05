import { avatarFormat, managedAvatarKey } from "../team-avatar";
import { avatarPrefix } from "@pontia/cowork-contract/constants";
import type { Env } from "../types";

export async function deleteAvatar(env: Env, { teamId, key }: { teamId: string; key: string }) {
  try {
    await env.PUBLIC_FILES.delete(key);
  } catch {
    await env.DB.prepare(
      "INSERT OR IGNORE INTO cowork_storage_cleanup_queue(id,team_id,target_kind,target_path) VALUES(?,?,'key',?)",
    )
      .bind(key, teamId, key)
      .run();
  }
}

export async function uploadAvatar<T>(
  sql: SqlStorage,
  env: Env,
  buffer: ArrayBuffer,
  commit: (url: string) => T,
) {
  const format = avatarFormat(buffer);
  const { team_id } = sql.exec<{ team_id: string }>("SELECT team_id FROM team_meta").one();
  const key = avatarPrefix(team_id) + crypto.randomUUID() + "." + format.ext;
  await env.PUBLIC_FILES.put(key, buffer, { httpMetadata: { contentType: format.type } });
  try {
    return commit(env.PUBLIC_FILES_ORIGIN + "/" + key);
  } catch (error) {
    await deleteAvatar(env, { teamId: team_id, key });
    throw error;
  }
}
export function replacedAvatar(sql: SqlStorage, origin: string, next: string | null) {
  const { team_id, avatar_url } = sql
    .exec<{ team_id: string; avatar_url: string | null }>(
      "SELECT team_id, avatar_url FROM team_meta",
    )
    .one();
  const previous = managedAvatarKey(origin, team_id, avatar_url);
  if (previous && previous !== managedAvatarKey(origin, team_id, next))
    return { teamId: team_id, key: previous };
}
