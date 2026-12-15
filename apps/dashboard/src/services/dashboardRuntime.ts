import type { DeviceRuntime } from "../device/runtime";

export function createLifecycle(device: DeviceRuntime) {
  function startDashboardRuntime(onDisconnected?: () => void, recovering = false): void {
    void Promise.allSettled([device.workspaceQueries.fetchWorkspaces()]);
    device.events.startEventStream(onDisconnected, recovering);
  }

  function stopDashboardRuntime(): void {
    device.events.stopEventStream();
  }

  function clearDashboardRuntimeState(): void {
    device.invalidation.clearDashboardQueries();
    device.connection.resetConnectionState();
    device.timeline.resetTimelineState();
    device.sessions.resetSessions();
  }
  return { startDashboardRuntime, stopDashboardRuntime, clearDashboardRuntimeState };
}
