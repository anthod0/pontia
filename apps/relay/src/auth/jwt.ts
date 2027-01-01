import { isEdgePort } from "@pontia/remote-access-core/edgeEndpoint";
import { base64url, jwtVerify } from "jose";
import { validate, version } from "uuid";
import type { Env } from "../env";

export const previewType = "pontia-preview+jwt",
  versionType = "pontia-edge-version+jwt",
  hookType = "pontia-webhook+jwt";

export function bearer(h: Headers) {
  return /^Bearer ([^\s,]+)$/.exec(h.get("authorization") ?? "")?.[1];
}

function uuid(x: unknown): x is string {
  return typeof x === "string" && validate(x) && version(x) !== 0;
}

export function device(x: unknown): x is string {
  return uuid(x) && version(x) === 7;
}

export async function verify(
  env: Env,
  token: string | undefined,
  type: "JWT" | typeof previewType | typeof versionType | typeof hookType,
  host?: string,
) {
  if (!token) return;
  try {
    const key = await crypto.subtle.importKey(
      "raw",
      new Uint8Array(base64url.decode(env.E2E_CAPABILITY_VERIFICATION_KEY)),
      "Ed25519",
      false,
      ["verify"],
    );
    const { payload: p, protectedHeader } = await jwtVerify(token, key, { algorithms: ["EdDSA"] });
    const { iat, exp, aud, port, hook_id } = p;
    const now = Math.floor(Date.now() / 1000);
    const max = type === versionType ? 60 : type === hookType ? Infinity : 14400;
    if (
      protectedHeader.typ !== type ||
      !uuid(aud) ||
      typeof iat !== "number" ||
      typeof exp !== "number" ||
      !Number.isSafeInteger(iat) ||
      !Number.isSafeInteger(exp) ||
      iat < 0 ||
      iat > now ||
      now >= exp ||
      exp - iat > max
    )
      return;
    if (type !== previewType && aud !== env.EDGE_ID) return;
    if (type === versionType) return { aud };
    const id = type === previewType ? p.did : p.device_id;
    if (!device(id)) return;
    if (type === previewType) {
      if (
        !host ||
        p.preview_host !== host ||
        p.purpose !== "localhost_preview" ||
        !uuid(p.sub) ||
        !isEdgePort(port)
      )
        return;
      return { aud, id: id.toLowerCase(), port, age: exp - now };
    }
    if (type === hookType)
      return uuid(hook_id) ? { aud, id: id.toLowerCase(), hook: hook_id.toLowerCase() } : undefined;
    if (uuid(p.user_id)) return { aud, id: id.toLowerCase() };
  } catch {
    return;
  }
}
