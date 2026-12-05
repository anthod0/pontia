import { avatarPrefix, teamFilesPrefix } from "@pontia/cowork-contract/constants";
type StorageBucket = Pick<R2Bucket, "delete" | "head" | "list">;

const hour = 60 * 60 * 1000;

const keyLimit = 50;
const prefixLimit = 5;
const prefixPageLimit = 8;
const prefixPageSize = 250;

type CleanupItem = {
  id: string;
  team_id: string;
  target_kind: "key" | "prefix";
  target_path: string;
  attempts: number;
  created_at: string;
};

async function deleteTarget(
  bucket: StorageBucket,
  prefix: string,
  item: CleanupItem,
  progress: { prefixPages: number; prefixObjectsDeleted: number },
): Promise<boolean> {
  if (item.target_kind === "key") {
    if (!item.target_path.startsWith(prefix)) throw new Error("Unexpected team object key");
    const object = await bucket.head(item.target_path);
    if (object && object.uploaded.getTime() <= Date.parse(item.created_at)) {
      await bucket.delete(item.target_path);
    }
    return true;
  }

  if (item.target_path !== prefix) throw new Error("Unexpected team prefix");
  while (progress.prefixPages < prefixPageLimit) {
    progress.prefixPages++;
    const page = await bucket.list({ prefix, limit: prefixPageSize });
    if (page.objects.length) {
      await bucket.delete(page.objects.map((object) => object.key));
      progress.prefixObjectsDeleted += page.objects.length;
    }
    if (!page.truncated) return true;
  }
  return false;
}

export async function cleanupCoworkStorage(
  now: Date,
  {
    DB,
    COWORK_FILES,
    PUBLIC_FILES,
  }: { DB: D1Database; COWORK_FILES: StorageBucket; PUBLIC_FILES: StorageBucket },
) {
  const deadline = now.toISOString();
  const select = `SELECT id, team_id, target_kind, target_path, attempts, created_at
    FROM cowork_storage_cleanup_queue AS q WHERE next_retry_at <= ?1`;
  const [keys, prefixes] = await DB.batch<CleanupItem>([
    DB.prepare(`${select} AND target_kind = 'key' ORDER BY next_retry_at, id LIMIT ?2`).bind(
      deadline,
      keyLimit,
    ),
    DB.prepare(`${select} AND target_kind = 'prefix' AND created_at < ?2
      AND NOT EXISTS (SELECT 1 FROM teams WHERE id = q.team_id)
      ORDER BY next_retry_at, id LIMIT ?3`).bind(
      deadline,
      new Date(now.getTime() - hour).toISOString(),
      prefixLimit,
    ),
  ]);

  const progress = { prefixPages: 0, prefixObjectsDeleted: 0 };
  let prefixesProcessed = 0;
  let errors = 0;
  for (const item of [...keys.results, ...prefixes.results]) {
    if (item.target_kind === "prefix") {
      if (progress.prefixPages === prefixPageLimit) break;
      prefixesProcessed++;
    }
    try {
      const avatars = avatarPrefix(item.team_id);
      const isAvatar = item.target_path.startsWith(avatars);
      if (
        !(await deleteTarget(
          isAvatar ? PUBLIC_FILES : COWORK_FILES,
          isAvatar ? avatars : teamFilesPrefix(item.team_id),
          item,
          progress,
        ))
      )
        break;
      await DB.prepare("DELETE FROM cowork_storage_cleanup_queue WHERE id = ?").bind(item.id).run();
    } catch (error) {
      errors++;
      const delay = Math.min(2 ** item.attempts, 24) * hour;
      await DB.prepare(
        `UPDATE cowork_storage_cleanup_queue
         SET attempts = attempts + 1, next_retry_at = ?, last_error = ?
         WHERE id = ? AND attempts = ?`,
      )
        .bind(
          new Date(now.getTime() + delay).toISOString(),
          error instanceof Error ? error.message : String(error),
          item.id,
          item.attempts,
        )
        .run();
    }
  }
  console.info({
    event: "cowork_storage_cleanup_finished",
    keysProcessed: keys.results.length,
    prefixesProcessed,
    ...progress,
    keyLimitReached: keys.results.length === keyLimit,
    prefixLimitReached: prefixes.results.length === prefixLimit,
    pageLimitReached: progress.prefixPages === prefixPageLimit,
    errors,
  });
}
