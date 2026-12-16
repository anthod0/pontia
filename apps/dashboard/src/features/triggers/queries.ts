import { createQuery } from "@tanstack/svelte-query";
import type { DeviceRuntime } from "../../device/runtime";
import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import { dashboardPath } from "$lib/navigation";
import type { Trigger } from "../../api/triggers";
import { chatPath, targetLabel } from "./model";
export function triggerList(device: DeviceRuntime, sidebar = false) {
  return createQuery(
    () => ({
      queryKey: [device.id, "triggers", "list"],
      queryFn: ({ signal }) => device.api.listTriggers(signal),
      refetchInterval: (q) =>
        sidebar
          ? 60000
          : Math.min(
              15,
              ...(q.state.data ?? [])
                .filter((r) => r.enabled)
                .map((r) => r.poll_interval_sec ?? 15),
            ) * 1000,
    }),
    () => device.queryClient,
  );
}
export function refresh(device: DeviceRuntime) {
  return device.queryClient.invalidateQueries({ queryKey: [device.id, "triggers"] });
}
export async function sendTest(device: DeviceRuntime, row: Trigger) {
  const { event } = await device.api.fireTrigger(row.trigger_id);
  if (event.delivery_status === "delivered")
    toast.success(translate("trigger.sent", { target: targetLabel(row, translate) }), {
      action: {
        label: translate("trigger.open") + " ↗",
        onClick: () => window.location.assign(dashboardPath(chatPath(event))),
      },
    });
  else toast.error(event.delivery_error || translate(`trigger.delivery.${event.delivery_status}`));
  await refresh(device);
  return event.event_id;
}

export function githubApps(device: DeviceRuntime, enabled: () => boolean = () => true) {
  return createQuery(
    () => ({
      queryKey: [device.id, "triggers", "githubApps"],
      enabled: enabled(),
      queryFn: ({ signal }) => device.api.githubApps(signal),
      refetchInterval: 15000,
    }),
    () => device.queryClient,
  );
}
