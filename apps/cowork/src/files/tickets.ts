import { SignJWT, jwtVerify } from "jose";
import { fail } from "../types";
import type { FileRow } from "../do/files";
type Purpose = "upload" | "download";
function key(secret: string) {
  const bytes = new TextEncoder().encode(secret);
  if (bytes.length < 32) throw new Error("JWT_SECRET requires 32 bytes");
  return bytes;
}
export async function issue(
  secret: string,
  purpose: Purpose,
  team: string,
  user: string,
  file: FileRow,
  cliUpload = false,
) {
  const exp = Math.floor(Date.now() / 1000) + (purpose === "upload" ? 300 : 60);
  const token = await new SignJWT({
    team,
    file: file.id,
    r2_key: file.r2_key,
    size_bytes: file.size_bytes,
  })
    .setProtectedHeader({ alg: "HS256", typ: "cowork-file+jwt" })
    .setSubject(user)
    .setAudience(purpose)
    .setExpirationTime(exp)
    .sign(key(secret));
  return {
    url: `/api/cowork/${purpose}s${cliUpload ? "/" : ""}?${purpose === "upload" ? "token" : "ticket"}=${token}`,
    expires_at: new Date(exp * 1000).toISOString(),
  };
}
export async function verify(secret: string, purpose: Purpose, token: string) {
  const bytes = key(secret);
  try {
    const { payload } = await jwtVerify(token, bytes, {
      audience: purpose,
      algorithms: ["HS256"],
      typ: "cowork-file+jwt",
      requiredClaims: ["exp", "sub", "team", "file"],
    });
    if (
      typeof payload.sub !== "string" ||
      typeof payload.team !== "string" ||
      typeof payload.file !== "string"
    )
      fail("unauthorized");
    return { user: payload.sub, team: payload.team, file: payload.file };
  } catch {
    fail("unauthorized");
  }
}
