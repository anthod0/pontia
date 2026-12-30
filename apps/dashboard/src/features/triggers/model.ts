import { ApiError } from "../../api/errors";
import type {
  GithubConfig,
  Destination,
  LoadInput,
  WebhookConfig,
  LoadConfig,
  Sample,
  Trigger,
  TriggerInput,
} from "../../api/triggers";
import type { Translator } from "$lib/i18n";
export const metrics = ["cpu_percent", "memory_percent", "disk_percent"] as const;
export type Metric = (typeof metrics)[number];
export const presets = [
  { name: "cpu", metric: "cpu_percent", threshold: 90, sustain: 300, cooldown: 1800 },
  { name: "disk", metric: "disk_percent", threshold: 90, sustain: 600, cooldown: 21600 },
] as const;
export function missingSigningSecret(input: TriggerInput) {
  switch (input.source_kind) {
    case "webhook":
      return !input.source_config.auth.secret_name.trim();
    case "stripe":
    case "linear":
    case "paddle":
    case "shopify":
    case "sentry":
      return !input.source_config.secret_name.trim();
    default:
      return false;
  }
}

export function commonInput(row?: Trigger, origin?: App.PageState["triggerOrigin"]) {
  return {
    name: row?.name ?? "",
    action_config: { note: row?.action_config.note ?? null },
    ...destination(row?.delivery_target_kind === "bot" ? row : undefined),
    ...(origin
      ? { delivery_target_id: origin.bot_id, delivery_topic_id: origin.topic_id ?? null }
      : {}),
  };
}
export function initialInput(row?: Trigger, origin?: App.PageState["triggerOrigin"]): LoadInput {
  const source: LoadConfig = {
    cpu_percent: 90,
    memory_percent: null,
    disk_percent: null,
    disk_path: "/",
    match_mode: "any",
    sustain_sec: 60,
    notify_on_recovery: false,
  };
  return {
    ...commonInput(row, origin),
    source_kind: "system_load",
    source_config: row?.source_kind === "system_load" ? { ...row.source_config } : source,
    poll_interval_sec: row?.poll_interval_sec ?? 15,
    cooldown_sec: row?.cooldown_sec ?? 300,
  };
}
export function destination(row?: Destination): Destination {
  return {
    delivery_target_kind: row?.delivery_target_kind ?? "bot",
    delivery_target_id: row?.delivery_target_id ?? "",
    delivery_topic_id: row?.delivery_topic_id ?? null,
  };
}
export function sameTarget(a: Destination, b: Destination) {
  return (
    a.delivery_target_kind === b.delivery_target_kind &&
    a.delivery_target_id === b.delivery_target_id &&
    a.delivery_topic_id === b.delivery_topic_id
  );
}
export function changedFields(row: TriggerInput, input: TriggerInput): Partial<TriggerInput> {
  return {
    ...(sameTarget(row, input) ? {} : destination(input)),
    ...Object.fromEntries(
      (["source_config", "action_config", "name", "poll_interval_sec", "cooldown_sec"] as const)
        .filter((k) => JSON.stringify(input[k]) !== JSON.stringify(row[k]))
        .map((k) => [k, input[k]]),
    ),
  };
}
export function selected(c: LoadConfig) {
  return metrics.filter((m) => c[m] != null);
}
export function reading(s: Sample | null | undefined, m: Metric, path: string) {
  return m === "disk_percent" ? (s?.disk?.path === path ? s.disk.used_percent : undefined) : s?.[m];
}
export function matches(c: LoadConfig, s: Sample) {
  const checks = selected(c).map((m) => (reading(s, m, c.disk_path) ?? -1) >= c[m]!);
  return c.match_mode === "all" ? checks.every(Boolean) : checks.some(Boolean);
}
export function duration(n: number, t: Translator) {
  if (!n) return t("trigger.immediate");
  if (n % 3600 === 0) return t("trigger.hours", { n: n / 3600 });
  if (n % 60 === 0) return t("trigger.minutes", { n: n / 60 });
  return t("trigger.seconds", { n });
}
export function rule(c: LoadConfig, t: Translator) {
  return selected(c)
    .map(
      (m) =>
        t(`trigger.${m}`) + (m === "disk_percent" ? " " + c.disk_path : "") + " ≥ " + c[m] + "%",
    )
    .join(" " + t(c.match_mode === "any" ? "trigger.or" : "trigger.and") + " ");
}
export function restoredBotTarget(row: Trigger, activeBots?: readonly { bot_id: string }[]) {
  return (
    row.disabled_reason === "bot_archived" &&
    (!row.delivery_topic_id || row.topic_status === "open") &&
    !!activeBots?.some((bot) => bot.bot_id === row.delivery_target_id)
  );
}
export function broken(row: Trigger) {
  return !row.enabled && !!row.disabled_reason && row.disabled_reason !== "manual";
}
export function targetLabel(r: Trigger, t: Translator) {
  return (
    (r.target_name || r.delivery_target_id) +
    (r.delivery_target_kind === "bot"
      ? " · " +
        (r.delivery_topic_id
          ? "#" + (r.topic_title || r.delivery_topic_id)
          : t("schedule.mainChat"))
      : "")
  );
}
export function chatPath(d: Destination) {
  const id = encodeURIComponent(d.delivery_target_id);
  return d.delivery_target_kind === "session"
    ? "/chat/" + id
    : "/bots/" +
        id +
        (d.delivery_topic_id ? "?topic=" + encodeURIComponent(d.delivery_topic_id) : "");
}
export function stateOf(r: Trigger, now: number) {
  if (!r.enabled) return broken(r) ? "broken" : "disabled";
  if (r.last_error) return "error";
  if (r.phase && r.phase !== "ok") return r.phase;
  return r.cooldown_until && Date.parse(r.cooldown_until) > now ? "cooling" : "ok";
}
export function clock(seconds: number) {
  return Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
}
export function date(value: string | null, locale: string, timeOnly = false) {
  return value
    ? new Date(value).toLocaleString(locale, {
        ...(timeOnly ? {} : { month: "short", day: "numeric" }),
        hour: "2-digit",
        minute: "2-digit",
        hour12: false,
      })
    : "—";
}
export function capacity(used: number, total: number) {
  return [used, total].map((v) => (v / 2 ** 30).toFixed(1)).join(" / ") + " GiB";
}
export function pendingSecretLabel(input: TriggerInput, t: Translator) {
  if (input.source_kind === "webhook") {
    if (input.source_config.auth.mode === "basic_auth") return t("hook.basicPending");
    if (input.source_config.auth.mode === "header_token") return t("hook.tokenPending");
  }
  return t("hook.pending");
}

export function authLabel(mode: WebhookConfig["auth"]["mode"], t: Translator) {
  return {
    basic_auth: t("hook.basicAuth"),
    header_token: t("hook.headerToken"),
    standard_webhooks: "Standard Webhooks",
    hmac_sha256: "HMAC-SHA256",
  }[mode];
}

export function triggerError(error: unknown, t: Translator) {
  if (error instanceof ApiError) {
    if (error.code === "remote_access_required") return t("hook.remote");
    if (error.code === "secret_exists") return t("hook.exists");
    if (error.message === "secret unavailable") return t("hook.missing");
    if (error.message === "invalid standard webhook key") return t("hook.standard");
  }
  return String(error);
}

export function githubSummary({ events, filters }: GithubConfig) {
  return [
    events
      .map((event) =>
        event === "workflow_run" && filters?.conclusions?.length
          ? event + " (" + filters.conclusions.join(", ") + ")"
          : event,
      )
      .join(", "),
    filters?.actions?.join(", "),
    filters?.branches?.join(", "),
    filters?.repos?.join(", "),
  ]
    .filter(Boolean)
    .join(" · ");
}
