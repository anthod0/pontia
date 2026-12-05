import { metadata, type FileRow } from "../do/files";
import * as tickets from "./tickets";
import type { Env } from "../types";

export async function uploadGrant(
  env: Env,
  user: string,
  team: string,
  file: FileRow,
  cliUpload = false,
) {
  if (file.status === "uploaded")
    return { file_id: file.id, deduplicated: true, upload_url: null, file: metadata(file) };
  const grant = await tickets.issue(env.JWT_SECRET, "upload", team, user, file, cliUpload);
  return {
    file_id: file.id,
    deduplicated: false,
    upload_url: grant.url,
    expires_at: grant.expires_at,
  };
}
