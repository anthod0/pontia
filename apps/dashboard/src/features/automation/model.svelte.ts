import { createQuery } from "@tanstack/svelte-query";
import { onMount } from "svelte";
import type { Schedule } from "../../api/types";
import type { Trigger } from "../../api/triggers";
import { useDeviceRuntime } from "../../device/context";
import { scheduleList } from "../schedules/queries";
import { triggerList } from "../triggers/queries";
import { createBotList } from "../bots/botDirectory.svelte";
import { restoredBotTarget, stateOf } from "../triggers/model";
import { botWorkflowsQuery } from "../workflows/queries";
import { workflowGroups } from "../workflows/model";

export const kinds = ["schedules", "triggers", "workflows"] as const;
export type Kind = (typeof kinds)[number];
export const titles = {
  schedules: "schedule.title",
  triggers: "trigger.title",
  workflows: "workflows.title",
} as const;

function split<T extends Schedule | Trigger>(
  rows: T[],
  botId: string,
  topicId: string | null,
  attention: (row: T) => boolean,
) {
  const own = rows.filter(
    (r) => r.delivery_target_kind === "bot" && r.delivery_target_id === botId,
  );
  const current = own.filter((r) => r.delivery_topic_id === topicId);
  const other = own.filter((r) => r.delivery_topic_id !== topicId);
  return {
    current,
    other,
    attention: current.filter(attention).length,
    otherAttention: other.filter(attention).length,
  };
}
export function automationLists(bot: () => string, topic: () => string | null) {
  const device = useDeviceRuntime();
  const schedules = scheduleList();
  const triggers = triggerList(device);
  const bots = createBotList(
    device,
    () => !!triggers.data?.some((row) => row.disabled_reason === "bot_archived"),
  );
  const workflows = createQuery(
    () => botWorkflowsQuery(device, bot(), topic()),
    () => device.queryClient,
  );
  let now = $state(Date.now());
  onMount(() => {
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
  const tasks = $derived(
    split(
      schedules.data ?? [],
      bot(),
      topic(),
      (r) => r.last_run?.status === "failed" || r.topic_status === "archived",
    ),
  );
  const events = $derived(
    split(triggers.data ?? [], bot(), topic(), (row) => {
      if (restoredBotTarget(row, bots.data)) return false;
      const state = stateOf(row, now);
      return state === "pending" || state === "alerting" || state === "error" || state === "broken";
    }),
  );
  const groups = $derived(workflowGroups(workflows.data ?? []));
  const order = ["blocked", "running", "paused", "pending"];
  const active = $derived(
    groups.active.sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state)),
  );
  const runs = $derived({
    current: active,
    attention: active.filter((r) => r.state === "blocked").length,
    other: groups.finished.filter((r) => now - Date.parse(r.updated_at) <= 7 * 86400000),
    otherAttention: 0,
  });
  return {
    queries: { schedules, triggers, workflows },
    get now() {
      return now;
    },
    get sections() {
      return { schedules: tasks, triggers: events, workflows: runs };
    },
    get finished() {
      return groups.finished;
    },
  };
}
