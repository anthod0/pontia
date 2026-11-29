import type { Translator } from "$lib/i18n";
import { statusLabel } from "$lib/i18n/status";

export function scheduleTitle(prompt: string) {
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

export function runStatus(state: string, t: Translator) {
  switch (state) {
    case "running":
      return t("schedule.running");
    case "completed":
      return t("schedule.completed");
    case "failed":
      return t("schedule.failed");
    case "session_unavailable":
      return t("schedule.unavailable");
    default:
      return statusLabel(state, t);
  }
}

export function updateCommand(id: string, cron: string) {
  const quote = (s: string) => "'" + s.replaceAll("'", "'\\''") + "'";
  return `pontia schedule update ${/^[\w-]+$/.test(id) ? id : quote(id)} --cron ${quote(cron)}`;
}
