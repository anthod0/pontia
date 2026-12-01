import type { DashboardClient } from "../../apps/dashboard/src/clients/contract";

export const dashboardClient: DashboardClient = {
  clientType: "opencode",
  displayName: () => "OpenCode",
  iconKey: () => "opencode",
  defaultForCreation: false,
  resumeWaitsForIdle: false,
  controlDetails: (session) => {
    const unavailableReason = (
      session.opencode as { unavailable_reason?: string | null } | undefined
    )?.unavailable_reason;
    return {
      connection: session.state === "exited" ? "exited" : unavailableReason ? "unavailable" : "connected",
      unavailableReason,
    };
  },
};
