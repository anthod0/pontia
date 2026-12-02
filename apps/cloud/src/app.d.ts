import "../worker-configuration.d.ts";
import type { Locale } from "$lib/paraglide/runtime";

interface CoworkInternalRpc {
  notifyTeamsDeviceRemoved(input: {
    deviceId: string;
    userId: string;
    targets: { teamId: string; doObjectId: string }[];
  }): Promise<{ failedTeamIds: string[] }>;
  publishReturn(input: {
    userId: string;
    requestId: string;
    body: string;
    sensitiveOverrideAck: boolean;
  }): Promise<
    | { status: 200; id: string; seq: number }
    | { status: 400; error: "invalid_input" }
    | { status: 401; error: "unauthorized" }
    | { status: 403; error: "forbidden" }
    | { status: 404; error: "not_found" }
    | { status: 409; error: "invalid_state" | "version_conflict" }
    | { status: 422; error: "sensitive_content_detected"; findings?: unknown[] }
  >;
}

// See https://svelte.dev/docs/kit/types#app.d.ts
// for information about these interfaces
declare global {
  namespace App {
    interface Locals {
      locale: Locale;
    }

    interface Platform {
      env: Omit<Env, "COWORK_SERVICE"> & {
        COWORK_SERVICE: CoworkInternalRpc;
        AUTH_ORIGIN: string;
        GOOGLE_CLIENT_ID: string;
        GOOGLE_CLIENT_SECRET: string;
        GITHUB_CLIENT_ID: string;
        GITHUB_CLIENT_SECRET: string;
        JWT_SECRET: string;
        OAUTH_COOKIE_SECRET: string;
        E2E_CAPABILITY_SIGNING_KEY: string;
        E2E_CAPABILITY_VERIFICATION_KEY: string;
        E2E_REGISTRATION_PROOF_PRIVATE_KEY: string;
        E2E_REGISTRATION_PROOF_PUBLIC_KEY: string;
        PREVIEW_ZONE?: string;
        CLOUDFLARE_PREVIEW_DNS_ZONE_ID: string;
        CLOUDFLARE_DNS_TOKEN: string;
        CLOUDFLARE_DNS_ZONE_ID: string;
        LEGACY_EDGE_DNS_OWNER_IDS?: string;
        EDGE_CONFIRM_RATE_LIMIT: RateLimit;
        EDGE_DNS_RATE_LIMIT: RateLimit;
        EDGE_HEALTH_RATE_LIMIT: RateLimit;
      };
      ctx: ExecutionContext;
      caches: CacheStorage;
      cf?: IncomingRequestCfProperties;
    }

    // interface Error {}
    // interface Locals {}
    // interface PageData {}
    // interface PageState {}
  }
}

export {};
