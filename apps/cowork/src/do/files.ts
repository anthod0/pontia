import {
  teamFilesPrefix,
  MAX_ATTACHMENTS,
  MAX_FILE_BYTES,
} from "@pontia/cowork-contract/constants";
import { v7 } from "uuid";
import { fail, type Env } from "../types";
import type { FileInput } from "../validation";
import { assertChannelAccess, readableChannel } from "./permissions";

export const stagingLifetime = { init: 15 * 60_000, uploaded: 24 * 3600_000 };
export function cutoff(status: keyof typeof stagingLifetime) {
  return new Date(Date.now() - stagingLifetime[status]).toISOString();
}

export type FileRow = {
  id: string;
  filename: string;
  content_type: string;
  size_bytes: number;
  width: number | null;
  height: number | null;
  channel_id: string;
  message_id: string | null;
  uploader_user_id: string;
  r2_key: string;
  status: "init" | "uploaded" | "bound";
  created_at: string;
};
export function metadata(f: FileRow) {
  const { id, filename, content_type, size_bytes, width, height } = f;
  return { id, filename, content_type, size_bytes, width, height, sha256: f.r2_key.slice(-64) };
}
export function reserve(
  sql: SqlStorage,
  user: string,
  cid: string,
  input: FileInput,
  quota: number,
  requestId: string | null = null,
) {
  if (assertChannelAccess(sql, user, cid).kind === "forum") fail("invalid_input");
  if (input.size_bytes > MAX_FILE_BYTES) fail("file_too_large");
  const { team_id } = sql.exec<{ team_id: string }>("SELECT team_id FROM team_meta").one();
  const key = teamFilesPrefix(team_id) + input.sha256;
  const staging = sql
    .exec<{ n: number; bytes: number }>(
      "SELECT count(*) AS n, coalesce(sum(size_bytes),0) AS bytes FROM team_files WHERE uploader_user_id=? AND status IN ('init','uploaded')",
      user,
    )
    .one();
  if (staging.n >= 50 || staging.bytes + input.size_bytes > 1024 ** 3)
    fail("storage_quota_exceeded");
  const { used, reserved } = sql
    .exec<{ used: number; reserved: number }>(
      `SELECT coalesce(sum(bytes),0) AS used, coalesce(max(CASE WHEN r2_key=? THEN bytes END),0) AS reserved
    FROM (SELECT r2_key,max(size_bytes) AS bytes FROM team_files GROUP BY r2_key)`,
      key,
    )
    .one();
  if (used + Math.max(0, input.size_bytes - reserved) > quota) fail("storage_quota_exceeded");
  const readable = sql
    .exec<FileRow>(
      `SELECT f.* FROM team_files f JOIN channels c ON c.id=f.channel_id WHERE r2_key=? AND
    ${readableChannel} AND ((status='uploaded' AND uploader_user_id=? AND f.created_at>?) OR
     status='bound') LIMIT 1`,
      key,
      user,
      user,
      cutoff("uploaded"),
    )
    .toArray()[0];
  if (readable && readable.size_bytes !== input.size_bytes) fail("invalid_input");
  const file = sql
    .exec<FileRow>(
      `INSERT INTO team_files(id,channel_id,uploader_user_id,r2_key,filename,content_type,size_bytes,width,height,status,source_request_id)
    VALUES(?,?,?,?,?,?,?,?,?,?,?) RETURNING *`,
      v7(),
      cid,
      user,
      key,
      input.filename,
      readable?.content_type ?? input.content_type,
      input.size_bytes,
      readable ? readable.width : (input.width ?? null),
      readable ? readable.height : (input.height ?? null),
      readable ? "uploaded" : "init",
      requestId,
    )
    .one();
  return { team_id, file };
}
export function access(
  sql: SqlStorage,
  user: string,
  id: string,
  operation: "read" | "put" | "delete",
) {
  const f =
    sql.exec<FileRow>("SELECT * FROM team_files WHERE id=?", id).toArray()[0] ?? fail("not_found");
  assertChannelAccess(sql, user, f.channel_id, { allowArchived: operation !== "put" });
  if ((operation !== "read" || f.status !== "bound") && f.uploader_user_id !== user)
    fail("not_found");
  if (operation === "delete" && f.status === "bound") fail("file_not_ready");
  if (operation === "put" && f.status !== "init") fail("file_not_ready");
  if (operation === "read" && f.status === "init") fail("file_not_ready");
  if (operation !== "delete" && f.status !== "bound" && f.created_at <= cutoff(f.status))
    fail("file_not_ready");
  return f;
}
export function bind(
  sql: SqlStorage,
  user: string,
  cid: string,
  mid: string,
  ids: string[],
  requestId: string | null = null,
) {
  const unique = [...new Set(ids)];
  if (unique.length > MAX_ATTACHMENTS) fail("too_many_attachments");
  return unique.map((id, index) => {
    const f =
      sql
        .exec<FileRow>(
          `UPDATE team_files SET status='bound',message_id=?,sort_order=? WHERE id=? AND channel_id=? AND uploader_user_id=? AND source_request_id IS ? AND status='uploaded' AND created_at>? RETURNING *`,
          mid,
          index,
          id,
          cid,
          user,
          requestId,
          cutoff("uploaded"),
        )
        .toArray()[0] ?? fail("file_not_ready");
    return metadata(f);
  });
}

export async function cleanUnusedKeys(
  sql: SqlStorage | null,
  env: Pick<Env, "COWORK_FILES" | "DB">,
  keys: string[],
) {
  const unused = [...new Set(keys)].filter(
    (key) =>
      !sql || !sql.exec("SELECT 1 FROM team_files WHERE r2_key=? LIMIT 1", key).toArray().length,
  );
  if (!unused.length) return;
  try {
    await env.COWORK_FILES.delete(unused);
  } catch {
    await env.DB.batch(
      unused.map((key) =>
        env.DB.prepare(
          "INSERT INTO cowork_storage_cleanup_queue(id,team_id,target_kind,target_path) VALUES(?,?,'key',?)",
        ).bind(v7(), key.split("/")[1], key),
      ),
    );
  }
}
