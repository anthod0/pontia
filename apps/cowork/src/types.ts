import type { TeamDurableObject } from "./do/team";

export interface Env {
  DB: D1Database;
  TEAM_DO: DurableObjectNamespace<TeamDurableObject>;
  JWT_SECRET: string;
  PUBLIC_DASHBOARD_ORIGIN: string;
  COWORK_RATE_LIMIT: RateLimit;
}
export interface Actor {
  userId: string;
  displayName: string | null;
  avatarUrl: string | null;
}
export interface ReturnInput {
  userId: string;
  requestId: string;
  body: string;
  sensitiveOverrideAck: boolean;
}
export const errors = {
  invalid_input: 400,
  unauthorized: 401,
  forbidden: 403,
  not_found: 404,
  invalid_invite: 410,
  request_expired: 410,
  version_conflict: 409,
  invalid_state: 409,
  sensitive_content_detected: 422,
  rate_limited: 429,
} as const;
export function fail(code: keyof typeof errors): never {
  throw new Error(code);
}
export function domainError(error: unknown) {
  if (error instanceof Error && Object.hasOwn(errors, error.message)) {
    const code = error.message as keyof typeof errors;
    return { error: code, status: errors[code] };
  }
  return null;
}
