import { refreshBotQueries } from "./botRefresh";
import type { DashboardStreamEvent } from "../api/types";
import type { DeviceRuntime } from "../device/runtime";

const botSnapshots = new Set<unknown>([
  "bot-summary",
  "bot-bookmarks",
  "bot-todos",
  "bot-topics",
  "bot-message-context",
  "bot-message-search",
]);

const mutableResources = new Set<unknown>([
  "bots",
  "bot-clients",
  "agent-clients",
  "agent-client-models",
  "bot-deletion-blockers",
  "workflows",
  "workflow",
  "session-workflow",
]);

export function createInvalidation(device: DeviceRuntime) {
  async function invalidateQueriesForDashboardEvent(
    streamEvent: DashboardStreamEvent,
  ): Promise<void> {
    if (streamEvent.kind === "memory_semantic_changed") {
      await device.queryClient.invalidateQueries({
        queryKey: device.memoryQueries.memoryKeys.semantic,
      });
      return;
    }
    if (streamEvent.kind === "workflow_changed" || streamEvent.kind === "workflows_resync") {
      await Promise.all([
        device.queryClient.invalidateQueries({ queryKey: [device.id, "schedules"] }),
        device.queryClient.invalidateQueries({ queryKey: ["workflows", device.id] }),
        device.queryClient.invalidateQueries({
          queryKey:
            streamEvent.kind === "workflow_changed"
              ? ["workflow", device.id, streamEvent.workflow_id]
              : ["workflow", device.id],
        }),
        device.queryClient.invalidateQueries({
          queryKey: ["bot-topics"],
          predicate: (query) => query.queryKey[2] === "detail",
        }),
        device.queryClient.invalidateQueries({ queryKey: ["session-workflow", device.id] }),
      ]);
      return;
    }
    if (streamEvent.kind !== "session_event") return;

    const sessionId = streamEvent.event.session_id;
    await Promise.all([
      device.queryClient.invalidateQueries({
        queryKey: device.sessionOverview.sessionOverviewKeys.all,
      }),
      device.sessionQueries.invalidateSessionDetail(sessionId),
      device.queryClient.invalidateQueries({
        queryKey: device.timelineQueries.timelineKeys.snapshot(sessionId),
        refetchType: "none" as const,
      }),
    ]);
  }

  function isMutableDashboardQuery(queryKey: readonly unknown[]): boolean {
    if (mutableResources.has(queryKey[0])) return true;
    if (queryKey[1] === "schedules") return true;
    if (queryKey[1] === "session-creation-options" || queryKey[1] === "memory") return true;
    if (queryKey[1] === device.sessionQueries.sessionKeys.all[1]) {
      if (queryKey[2] === "optimistic-chat") return false;
      if (queryKey[2] === "timeline") return queryKey[3] === "snapshot";
      return queryKey[2] === "overview" || queryKey[2] === "detail";
    }
    return (
      queryKey[1] === device.workspaceQueries.workspaceKeys.all[1] ||
      queryKey[1] === device.workspaceQueries.workspaceRootKeys.all[1] ||
      queryKey[1] === device.agentProfileQueries.agentProfileKeys.all[1]
    );
  }

  async function invalidateQueriesAfterConnectionRecovery(): Promise<void> {
    await Promise.all([
      refreshBotQueries(device.queryClient, {
        predicate: (query) => botSnapshots.has(query.queryKey[0]),
      }),
      device.queryClient.invalidateQueries({
        predicate: (query) =>
          !botSnapshots.has(query.queryKey[0]) &&
          (query.state.status === "error" || isMutableDashboardQuery(query.queryKey)),
      }),
    ]);
  }

  function clearDashboardQueries(): void {
    device.queryClient.clear();
  }
  return {
    invalidateQueriesForDashboardEvent,
    invalidateQueriesAfterConnectionRecovery,
    clearDashboardQueries,
  };
}
