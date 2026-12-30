export interface Destination {
  delivery_target_kind: "session" | "bot";
  delivery_target_id: string;
  delivery_topic_id: string | null;
}
export interface LoadConfig {
  cpu_percent: number | null;
  memory_percent: number | null;
  disk_percent: number | null;
  disk_path: string;
  match_mode: "any" | "all";
  sustain_sec: number;
  notify_on_recovery: boolean;
}
interface Disk {
  path: string;
  used_percent: number;
  used_bytes: number;
  total_bytes: number;
}
export interface Sample {
  hostname: string;
  sampled_at: string;
  cpu_percent: number;
  cpu_cores: number;
  load_avg: number[];
  memory_percent: number;
  memory_used_bytes: number;
  memory_total_bytes: number;
  disk: Disk | null;
}
export interface Snapshot extends Sample {
  disks: Disk[];
}
export type WebhookAuth =
  | { mode: "basic_auth"; username: string; secret_name: string }
  | { mode: "header_token"; secret_name: string; header?: string; prefix?: string }
  | { mode: "standard_webhooks"; secret_name: string; tolerance_sec?: number }
  | {
      mode: "hmac_sha256";
      secret_name: string;
      header?: string;
      prefix?: string;
      encoding?: "hex" | "base64";
    };
export interface WebhookConfig {
  preset: "generic";
  auth: WebhookAuth;
  dedup?: { mode?: "header" | "body_hash" | "none"; window_sec?: number };
  format?: { title_field?: string; summary_fields?: string[] };
}
export interface WebhookInfo {
  hook_url?: string;
  masked_url?: string;
  last_received_at: string | null;
  last_auth_error: string | null;
  last_auth_error_at: string | null;
}
interface BaseInput extends Destination {
  name: string;
  action_config: { note: string | null };
  cooldown_sec: number;
}
export interface RssInput extends BaseInput {
  source_kind: "rss";
  source_config: { url: string; keyword: string | null };
  poll_interval_sec: number;
}
export interface PathWatchInput extends BaseInput {
  source_kind: "path_watch";
  source_config: { path: string; filename: string | null; extension: string | null };
  poll_interval_sec: number;
}
export interface LoadInput extends BaseInput {
  source_kind: "system_load";
  source_config: LoadConfig;
  poll_interval_sec: number;
}
export interface StripeInput extends BaseInput {
  source_kind: "stripe";
  source_config: { secret_name: string };
  poll_interval_sec?: null;
  disabled?: boolean;
}
export interface LinearInput extends BaseInput {
  disabled?: boolean;
  source_kind: "linear";
  source_config: { secret_name: string };
  poll_interval_sec?: null;
}
export interface PaddleInput extends BaseInput {
  disabled?: boolean;
  source_kind: "paddle";
  source_config: { secret_name: string };
  poll_interval_sec?: null;
}
export interface ShopifyInput extends BaseInput {
  disabled?: boolean;
  source_kind: "shopify";
  source_config: { secret_name: string };
  poll_interval_sec?: null;
}
export interface SentryInput extends BaseInput {
  disabled?: boolean;
  source_kind: "sentry";
  source_config: { secret_name: string };
  poll_interval_sec?: null;
}
export interface WebhookInput extends BaseInput {
  disabled?: boolean;
  source_kind: "webhook";
  source_config: WebhookConfig;
  poll_interval_sec?: null;
}
export interface GithubApp {
  app_record_id: string;
  name: string;
  install_url: string;
  settings_url: string;
  installation_count: number;
  installed_repos: string[];
  subscribed_events: string[] | null;
  webhook: Omit<WebhookInfo, "last_auth_error_at"> & {
    last_ping_at: string | null;
    trigger_count: number;
  };
}
export interface GithubManifest {
  action_url: string;
  manifest: Record<string, unknown>;
}
export interface GithubConfig {
  app_id: string;
  events: string[];
  filters?: {
    repos?: string[];
    actions?: string[];
    conclusions?: string[];
    branches?: string[];
    labels?: string[];
    ignore_bots?: boolean;
    ignore_drafts?: boolean;
  };
}
export interface GithubInput extends BaseInput {
  source_kind: "github";
  source_config: GithubConfig;
  poll_interval_sec?: null;
}
export interface XStreamInput extends BaseInput {
  source_kind: "x_stream";
  poll_interval_sec?: null;
  source_config: { secret_name: string; rule: string };
}
export type TriggerInput =
  | XStreamInput
  | RssInput
  | PathWatchInput
  | LoadInput
  | LinearInput
  | PaddleInput
  | ShopifyInput
  | SentryInput
  | StripeInput
  | WebhookInput
  | GithubInput;

export interface TriggerEvent extends Destination {
  event_id: string;
  event_kind: "fired" | "recovered" | "suppressed" | "test";
  delivery_status:
    | "pending"
    | "delivered"
    | "permanent_failure"
    | "retryable_failure"
    | "uncertain"
    | "suppressed";
  summary: string;
  payload: { sample?: Sample; text?: string; cooldown_until?: string | null };
  delivery_error: string | null;
  occurrence_count: number;
  occurred_at: string;
}
export type Trigger = (
  | (XStreamInput & { webhook?: null })
  | (GithubInput & { webhook?: null })
  | ((LoadInput | RssInput | PathWatchInput) & { webhook?: null })
  | ((WebhookInput | LinearInput | PaddleInput | ShopifyInput | SentryInput | StripeInput) & {
      webhook: WebhookInfo;
    })
) & {
  trigger_id: string;
  enabled: boolean;
  disabled_reason:
    | "manual"
    | "bot_deleted"
    | "bot_archived"
    | "topic_archived"
    | "target_unavailable"
    | null;
  phase: null | "ok" | "pending" | "alerting";
  breach_since: string | null;
  alerted_at: string | null;
  cooldown_until: string | null;
  last_checked_at: string | null;
  last_triggered_at: string | null;
  last_sample: Sample | null;
  last_error: string | null;
  consecutive_errors: number;
  target_name: string | null;
  target_state: import("./types").Schedule["target_state"];
  topic_title: string | null;
  topic_status: string | null;
  last_event: TriggerEvent | null;
};
export interface Preview {
  message: string;
  evaluation: { sample?: Sample; text?: string; matched?: boolean };
  invalid_reason: string | null;
}
