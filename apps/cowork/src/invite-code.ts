import { base64url } from "jose";

export function newInviteCode() {
  return base64url.encode(crypto.getRandomValues(new Uint8Array(8))).slice(0, 10);
}
