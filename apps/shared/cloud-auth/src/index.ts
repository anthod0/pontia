import { base64url, compactVerify } from "jose";
export const ACCESS_TOKEN_ALGORITHM = "HS256";
export const ACCESS_TOKEN_TYPE = "at+jwt";
export const LOGIN_COOKIE_NAME = "__Host-_at";
export class AuthError extends Error {
  constructor(
    public readonly code:
      | "invalid_credentials"
      | "invalid_oauth"
      | "account_conflict"
      | "provider_failed",
  ) {
    super(code);
  }
}
export interface LoginClaims {
  sub: string;
  iat: number;
  exp: number;
  user_id: string;
  display_name: string | null;
  avatar_url: string | null;
}

const uuidv7 = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
export function isUuidV7(value: string) {
  return uuidv7.test(value);
}
export const ACCESS_TOKEN_SECONDS = 15 * 60;

export function signingKey(secret: string) {
  const key = new TextEncoder().encode(secret);
  if (key.length < 32)
    throw new Error("Authentication signing keys must contain at least 32 bytes");
  return key;
}

// Expiration is checked separately so only renewal and logout can accept expired credentials.
export async function verifySignedLogin(
  token: string,
  secret: string,
  now = new Date(),
): Promise<LoginClaims> {
  const key = signingKey(secret);
  try {
    const { payload, protectedHeader } = await compactVerify(token, key, {
      algorithms: [ACCESS_TOKEN_ALGORITHM],
    });
    const claims = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(payload));
    const seconds = Math.floor(now.getTime() / 1000);
    if (
      protectedHeader.typ !== ACCESS_TOKEN_TYPE ||
      !claims ||
      typeof claims !== "object" ||
      typeof claims.sub !== "string" ||
      !isUuidV7(claims.sub) ||
      claims.sub !== claims.sub.toLowerCase() ||
      typeof claims.user_id !== "string" ||
      !isUuidV7(claims.user_id) ||
      claims.user_id !== claims.user_id.toLowerCase() ||
      !Number.isSafeInteger(claims.iat) ||
      claims.iat < 0 ||
      claims.iat > seconds ||
      !Number.isSafeInteger(claims.exp) ||
      claims.exp <= claims.iat ||
      claims.exp > claims.iat + ACCESS_TOKEN_SECONDS ||
      !(claims.display_name === null || typeof claims.display_name === "string") ||
      !(claims.avatar_url === null || typeof claims.avatar_url === "string") ||
      ("nbf" in claims && (!Number.isSafeInteger(claims.nbf) || claims.nbf > seconds))
    ) {
      throw new AuthError("invalid_credentials");
    }
    return claims;
  } catch {
    throw new AuthError("invalid_credentials");
  }
}

export async function verifyLogin(token: string, secret: string, now = new Date()) {
  const claims = await verifySignedLogin(token, secret, now);
  if (claims.exp <= Math.floor(now.getTime() / 1000)) throw new AuthError("invalid_credentials");
  return claims;
}

export async function sha256Base64url(value: string) {
  return base64url.encode(
    new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value))),
  );
}
