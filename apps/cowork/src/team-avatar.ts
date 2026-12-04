import { fail } from "./types";

export const avatarMaxSize = 2 * 1024 * 1024;
export const avatarPrefix = (teamId: string) => `cowork/team-avatars/${teamId}/`;

export function managedAvatarKey(origin: string, teamId: string, avatar: string | null) {
  const url = avatar && URL.parse(avatar);
  if (url && url.origin === origin && url.pathname.startsWith("/" + avatarPrefix(teamId))) {
    return url.pathname.slice(1);
  }
}

export function avatarFormat(buffer: ArrayBuffer) {
  const bytes = new Uint8Array(buffer);
  const startsWith = (...signature: number[]) => signature.every((byte, i) => bytes[i] === byte);
  if (startsWith(137, 80, 78, 71, 13, 10, 26, 10)) return { ext: "png", type: "image/png" };
  if (startsWith(255, 216, 255)) return { ext: "jpg", type: "image/jpeg" };
  const header = String.fromCharCode(...bytes.subarray(0, 12));
  if (header.startsWith("GIF87a") || header.startsWith("GIF89a"))
    return { ext: "gif", type: "image/gif" };
  if (header.startsWith("RIFF") && header.slice(8) === "WEBP")
    return { ext: "webp", type: "image/webp" };
  fail("unsupported_image");
}
