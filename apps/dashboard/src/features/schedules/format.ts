import type { Translator } from "$lib/i18n";
import { statusLabel } from "$lib/i18n/status";

import type { Schedule, ScheduleRun } from "../../api/types";

export function scheduleTitle(
  task: { workflow: { title: string } } | { workflow: null; prompt: string },
) {
  if (task.workflow !== null) return task.workflow.title;
  const prompt = task.prompt;
  const first = [
    ...prompt
      .trim()
      .split(/[。！？!?\n]|\.\s/u, 1)[0]
      .trim(),
  ];
  return first.length > 40 ? first.slice(0, 40).join("") + "…" : first.join("");
}

export function cadence(expression: string, locale: string, t: Translator) {
  const [minute, hour, day, month, weekday] = expression.split(/\s+/);
  if (day !== "*" || month !== "*") return expression;
  if (hour === "*" && weekday === "*") {
    if (/^\*\/\d+$/.test(minute)) return t("schedule.minutes", { n: minute.slice(2) });
    if (/^\d+$/.test(minute)) return t("schedule.hourly", { n: minute });
  }
  if (!/^\d+$/.test(hour) || !/^\d+$/.test(minute)) return expression;
  const time = [hour, minute].map((v) => v.padStart(2, "0")).join(":");
  if (weekday === "*") return t("schedule.daily", { time });
  if (weekday === "1-5") return t("schedule.workdays", { time });
  if (/^[0-6]$/.test(weekday)) {
    const day = new Intl.DateTimeFormat(locale, { weekday: "long", timeZone: "UTC" }).format(
      Date.UTC(2023, 0, 1 + Number(weekday)),
    );
    return t("schedule.weekly", { day, time });
  }
  return expression;
}

export function slot(value: string | null, timeZone: string, locale: string) {
  return value
    ? new Intl.DateTimeFormat(locale, {
        timeZone,
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
        hourCycle: "h23",
      }).format(new Date(value))
    : "—";
}

export function scheduleTopicPath(task: Schedule) {
  if (!task.delivery_topic_id || !task.topic_status) return null;
  return `/bots/${encodeURIComponent(task.delivery_target_id)}?topic=${encodeURIComponent(task.delivery_topic_id)}`;
}

export function runPath(task: Schedule, run: ScheduleRun) {
  if (run.workflow_id && run.workflow_progress) {
    const destination = run.workflow_bot_destination;
    const id = destination?.bot_id ?? task.delivery_target_id;
    if (id === task.delivery_target_id && task.target_state === null) return null;
    const query = new URLSearchParams({ workflow: run.workflow_id });
    const topic = destination ? destination.topic_id : task.topic_status && task.delivery_topic_id;
    if (topic) query.set("topic", topic);
    const page = task.delivery_target_kind === "bot" ? "bots" : "chat";
    return `/${page}/${encodeURIComponent(id)}?${query}`;
  }
  return run.session_id && run.session_state ? "/chat/" + encodeURIComponent(run.session_id) : null;
}

export function runStatus(run: ScheduleRun, t: Translator) {
  if (run.workflow_progress) {
    const { state, completed, total } = run.workflow_progress;
    return `${t(`workflows.state.${state}`)} · ${completed}/${total}`;
  }
  switch (run.status) {
    case "skipped":
      return t("schedule.skipped");
    case "workflow_unavailable":
      return t("schedule.workflowUnavailable");
    case "running":
      return t("schedule.running");
    case "completed":
      return t("schedule.completed");
    case "failed":
      return t("schedule.failed");
    case "session_unavailable":
      return t("schedule.unavailable");
    default:
      return statusLabel(run.status, t);
  }
}

export function longInstructions(text: string) {
  return text.length > 150 || text.split("\n").length > 5;
}
