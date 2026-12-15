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
export interface TriggerInput extends Destination {
  name: string;
  source_config: LoadConfig;
  action_config: { note: string | null };
  poll_interval_sec: number;
  cooldown_sec: number;
}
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
  payload: { sample: Sample; breached: string[]; cooldown_until: string | null };
  delivery_error: string | null;
  occurrence_count: number;
  occurred_at: string;
}
export interface Trigger extends TriggerInput {
  trigger_id: string;
  enabled: boolean;
  disabled_reason: "manual" | "bot_deleted" | "topic_archived" | "target_unavailable" | null;
  phase: "ok" | "pending" | "alerting";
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
}
export interface Preview {
  message: string;
  evaluation: { sample: Sample; matched: boolean };
  invalid_reason: string | null;
}
