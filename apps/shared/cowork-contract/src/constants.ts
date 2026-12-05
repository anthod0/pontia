export const DEFAULT_STORAGE_QUOTA = 10 * 1024 ** 3;
export const DEFAULT_MAX_TEAM_MEMBERS = 20;
export const MAX_OWNED_TEAMS = 3;
export const MAX_FILE_BYTES = 100 * 1024 ** 2;
export const MAX_ATTACHMENTS = 10;
export const MAX_MESSAGE_LENGTH = 16000;
export const ACTIVE_HEARTBEAT_SECONDS = 60;
export const IDLE_HEARTBEAT_SECONDS = 300;
export const HEARTBEAT_LEASE_SECONDS = 180;
export const RESERVED_TEAM_SLUGS = ["new", "join", "inbox", "settings"];
export const avatarMaxSize = 2 * 1024 * 1024;
export const avatarPrefix = (teamId: string) => `cowork/team-avatars/${teamId}/`;
export const teamFilesPrefix = (teamId: string) => `teams/${teamId}/files/`;
export function isCoworkRegionBlocked(country: string | null | undefined) {
  return country?.toUpperCase() === "CN";
}
