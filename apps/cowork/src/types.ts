import { COWORK_ERRORS, type CoworkErrorCode } from "@pontia/cowork-contract/errors";
import type { TeamDurableObject } from "./do/team";

export interface Env {
  DB: D1Database;
  COWORK_FILES: R2Bucket;
  PUBLIC_FILES: R2Bucket;
  PUBLIC_FILES_ORIGIN: string;
  TEAM_DO: DurableObjectNamespace<TeamDurableObject>;
  JWT_SECRET: string;
  PUBLIC_DASHBOARD_ORIGIN: string;
  FILE_INIT_RATE_LIMIT: RateLimit;
  COWORK_RATE_LIMIT: RateLimit;
}
export interface Actor {
  userId: string;
  displayName: string | null;
  avatarUrl: string | null;
}
export function fail(code: CoworkErrorCode): never {
  throw new Error(code);
}
export function domainError(error: unknown) {
  if (error instanceof Error && Object.hasOwn(COWORK_ERRORS, error.message)) {
    const code = error.message as CoworkErrorCode;
    return { error: code, status: COWORK_ERRORS[code] };
  }
  return null;
}
