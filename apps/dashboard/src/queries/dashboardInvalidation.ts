import { get } from "svelte/store";
import type { SessionResources } from "./sessions";
import { refreshBotQueries } from "./botRefresh";
import type { DashboardStreamEvent, SessionView } from "../api/types";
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

const overviewEvents = new Set([
  "session.created",
  "session.starting",
  "session.resuming",
  "session.started",
  "session.ready",
  "session.exit_requested",
  "session.exited",
  "session.error",
  "session.title_updated",
  "interaction.blocked",
  "interaction.unblocked",
  "turn.created",
  "turn.queued",
  "turn.started",
  "turn.interrupt_requested",
  "turn.completed",
  "turn.failed",
  "turn.dispatch_failed",
  "turn.interrupted",
]);

function eventResources(type: string): SessionResources {
  if (type.startsWith("inbox.")) return { queue: true };
  if (
    type === "turn.output" ||
    type === "turn.timeline_boundary_recovered" ||
    type === "turn.topology_recovered"
  )
    return { turns: true };
  if (type.startsWith("turn.") || type === "session.exited" || type === "session.error")
    return { session: true, turns: true };
  return { session: true };
}

export function createInvalidation(device: DeviceRuntime) {
  let overviewTimer: ReturnType<typeof setTimeout> | undefined;
  function cancelOverviewRefresh() {
    clearTimeout(overviewTimer);
    overviewTimer = undefined;
  }
  function scheduleOverviewRefresh() {
    cancelOverviewRefresh();
    overviewTimer = setTimeout(() => {
      overviewTimer = undefined;
      void device.sessionOverview.invalidateSessionOverview();
    }, 250);
  }

  async function refreshChanged(sessionId: string, resources: SessionResources) {
    const queries = device.sessionQueries;
    queries.markSessionResourcesDirty(sessionId, resources);
    // Coalesce frames decoded together and recheck the selection before fetching.
    await Promise.resolve();
    if (sessionId !== get(device.sessions.selectedSessionId)) {
      const keys = queries.sessionKeys;
      for (const key of [
        resources.session && keys.detail(sessionId),
        resources.turns && keys.turns(sessionId),
        resources.queue && keys.queue(sessionId),
      ]) {
        if (key)
          void device.queryClient.invalidateQueries({
            queryKey: key,
            exact: true,
            refetchType: "none",
          });
      }
      return;
    }
    await queries.refreshSessionResources(sessionId, resources);
  }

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
    if (streamEvent.kind === "session_state_changed") {
      if (streamEvent.scope === "management") scheduleOverviewRefresh();
      return refreshChanged(
        streamEvent.session_id,
        streamEvent.scope === "queue" ? { queue: true } : { session: true },
      );
    }
    if (streamEvent.kind === "session_state_resync") {
      scheduleOverviewRefresh();
      const id = get(device.sessions.selectedSessionId);
      if (id) await refreshChanged(id, { session: true, queue: true });
      return;
    }
    if (streamEvent.kind === "client_health_changed") {
      const id = get(device.sessions.selectedSessionId);
      if (!id) return;
      const session = device.queryClient.getQueryData<SessionView>(
        device.sessionQueries.sessionKeys.detail(id),
      );
      if (!session || session.client_type === streamEvent.client_type)
        await refreshChanged(id, { session: true });
      return;
    }
    if (streamEvent.kind !== "session_event") return;

    const event = streamEvent.event;
    device.sessionQueries.appendSessionEvent(event);
    if (overviewEvents.has(event.type)) scheduleOverviewRefresh();
    if (
      event.type.startsWith("turn.") ||
      event.type.startsWith("session.compaction_") ||
      event.type === "session.error"
    ) {
      void device.queryClient.invalidateQueries({
        queryKey: device.timelineQueries.timelineKeys.snapshot(event.session_id),
        refetchType: "none",
      });
    }
    await refreshChanged(event.session_id, eventResources(event.type));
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
    cancelOverviewRefresh();
    const selected = get(device.sessions.selectedSessionId);
    if (selected)
      device.sessionQueries.markSessionResourcesDirty(selected, {
        session: true,
        turns: true,
        queue: true,
        events: true,
      });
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
    cancelOverviewRefresh();
    device.queryClient.clear();
  }
  return {
    invalidateQueriesForDashboardEvent,
    invalidateQueriesAfterConnectionRecovery,
    clearDashboardQueries,
    cancelOverviewRefresh,
  };
}
