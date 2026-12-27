import Lightning from "phosphor-svelte/lib/LightningIcon";
import Clock from "phosphor-svelte/lib/ClockCountdownIcon";

export const automation = [
  { path: "/schedules", label: "schedule.title", icon: Clock },
  { path: "/triggers", label: "trigger.title", icon: Lightning },
] as const;

export const apps = { path: "/apps", label: "mcp.title" } as const;
export const devicePages = [apps, ...automation];
