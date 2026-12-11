import { createMutation, createQuery } from "@tanstack/svelte-query";
import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import { useDeviceRuntime } from "../../device/context";
import type { ScheduleRun } from "../../api/types";
import { ApiError } from "../../api/errors";

export function scheduleList() {
  const device = useDeviceRuntime();
  return createQuery(
    () => ({
      queryKey: [device.id, "schedules", "list"],
      queryFn: ({ signal }) => device.api.listSchedules(signal),
    }),
    () => device.queryClient,
  );
}

/** One Schedule, or `null` once it has been deleted. */
export function scheduleDetail(id: () => string, enabled: () => boolean = () => true) {
  const device = useDeviceRuntime();
  return createQuery(
    () => ({
      queryKey: [device.id, "schedules", id(), "detail"],
      enabled: enabled(),
      retry: false,
      queryFn: async ({ signal }) => {
        try {
          return await device.api.getSchedule(id(), signal);
        } catch (e) {
          if (e instanceof ApiError && e.status === 404) return null;
          throw e;
        }
      },
    }),
    () => device.queryClient,
  );
}

export function scheduleActions(id: () => string, onRun?: (run: ScheduleRun) => void) {
  const device = useDeviceRuntime();
  return createMutation(
    () => ({
      mutationFn: async (action: "run" | "enable" | "disable" | "delete") => {
        const task = id();
        if (action === "run") {
          const run = await device.api.runSchedule(task);
          onRun?.(run);
          return run;
        } else if (action === "delete") await device.api.deleteSchedule(task);
        else await device.api.setScheduleEnabled(task, action === "enable");
      },
      onSuccess: async (run, action) => {
        toast.success(
          translate(
            action === "run"
              ? run?.skip_reason
                ? "schedule.skipped"
                : "schedule.started"
              : action === "delete"
                ? "schedule.deleted"
                : action === "enable"
                  ? "schedule.enabled"
                  : "schedule.disabled",
          ),
        );
        await device.queryClient.invalidateQueries({ queryKey: [device.id, "schedules"] });
      },
    }),
    () => device.queryClient,
  );
}
