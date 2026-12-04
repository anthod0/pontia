type StorageBucket = Pick<R2Bucket, "delete" | "head" | "list">;

const hour = 60 * 60 * 1000;

type CleanupItem = {
  id: string;
  team_id: string;
  target_kind: "key" | "prefix";
  target_path: string;
  attempts: number;
  created_at: string;
};

async function deleteTarget(bucket: StorageBucket, item: CleanupItem) {
  const prefix = `teams/${item.team_id}/files/`;
  if (item.target_kind === "key") {
    if (!item.target_path.startsWith(prefix)) throw new Error("Unexpected team object key");
    const object = await bucket.head(item.target_path);
    if (object && object.uploaded.getTime() <= Date.parse(item.created_at)) {
      await bucket.delete(item.target_path);
    }
    return;
  }

  if (item.target_path !== prefix) throw new Error("Unexpected team prefix");
  for (;;) {
    const page = await bucket.list({ prefix, limit: 1000 });
    if (!page.objects.length) return;
    await bucket.delete(page.objects.map((object) => object.key));
  }
}

export async function cleanupCoworkStorage(
  now: Date,
  { DB, COWORK_FILES }: { DB: D1Database; COWORK_FILES: StorageBucket },
) {
  const { results } = await DB.prepare(
    `SELECT id, team_id, target_kind, target_path, attempts, created_at
     FROM cowork_storage_cleanup_queue AS q
     WHERE next_retry_at <= ?1 AND (target_kind = 'key' OR (
       created_at < ?2 AND NOT EXISTS (SELECT 1 FROM teams WHERE id = q.team_id)
     ))
     ORDER BY next_retry_at, id`,
  )
    .bind(now.toISOString(), new Date(now.getTime() - hour).toISOString())
    .all<CleanupItem>();

  for (const item of results) {
    try {
      await deleteTarget(COWORK_FILES, item);
      await DB.prepare("DELETE FROM cowork_storage_cleanup_queue WHERE id = ?").bind(item.id).run();
    } catch (error) {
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
}
