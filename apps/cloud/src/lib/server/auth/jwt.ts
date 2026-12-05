import {
  ACCESS_TOKEN_ALGORITHM,
  ACCESS_TOKEN_TYPE,
  ACCESS_TOKEN_SECONDS,
  signingKey,
  AuthError,
} from "@pontia/cloud-auth";
import { SignJWT } from "jose";
import type { Database } from "@pontia/cloud-db";
import { activeLogin } from "./identity";

export async function issueLogin(
  db: Database,
  id: string,
  secret: string,
  now = new Date(),
  userId?: string,
) {
  const login = await activeLogin(db, id, userId, now);
  if (!login || !login.expiresAt) throw new AuthError("invalid_credentials");
  const iat = Math.floor(now.getTime() / 1000);
  const exp = Math.min(iat + ACCESS_TOKEN_SECONDS, Math.floor(Date.parse(login.expiresAt) / 1000));
  if (exp <= iat) throw new AuthError("invalid_credentials");
  const token = await new SignJWT({
    user_id: login.userId,
    display_name: login.displayName,
    avatar_url: login.avatarUrl,
  })
    .setProtectedHeader({ alg: ACCESS_TOKEN_ALGORITHM, typ: ACCESS_TOKEN_TYPE })
    .setSubject(login.id)
    .setIssuedAt(iat)
    .setExpirationTime(exp)
    .sign(signingKey(secret));
  return { token, expiresAt: new Date(exp * 1000) };
}
