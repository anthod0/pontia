import { get } from "svelte/store";
import type { DeviceRuntime } from "../device/runtime";
import { hasTimelineSnapshot } from "../stores/timeline";

export function createSnapshotRefresh(device: DeviceRuntime) {
  async function refreshSelectedSession(sessionId: string, signal: AbortSignal): Promise<void> {
    const detail = await device.sessions.loadSessionDetail(sessionId, { showLoading: false });
    if (signal.aborted || get(device.sessions.selectedSessionId) !== sessionId || !detail) return;
    if (!detail.session.capabilities.timeline) {
      device.timeline.resetTimelineState(sessionId);
      return;
    }
    const topology = detail.session.capabilities.topology === true;
    const timeline = get(device.timeline.timelineState);
    if (
      hasTimelineSnapshot(timeline, sessionId) &&
      timeline.mode === (topology ? "tree" : "linear")
    ) {
      await device.timeline.refreshSessionTimeline(sessionId);
      return;
    }
    await device.timeline.loadSessionTimeline(sessionId, {
      mode: "rebuild",
      topology,
    });
  }

  async function refreshDashboardSnapshot(signal: AbortSignal): Promise<void> {
    const sessionId = get(device.sessions.selectedSessionId);
    const refreshes: Promise<unknown>[] = [
      device.invalidation.invalidateQueriesAfterConnectionRecovery(),
    ];

    if (sessionId) refreshes.push(refreshSelectedSession(sessionId, signal));

    await Promise.allSettled(refreshes);
  }
  return { refreshDashboardSnapshot };
}
