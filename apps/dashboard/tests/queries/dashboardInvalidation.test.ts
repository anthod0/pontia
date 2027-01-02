import { testDevice } from "../deviceFixture";
import { afterEach, expect, test, vi } from "vitest";
import type { DashboardStreamEvent } from "../../src/api/types";
const {
  clearDashboardQueries,
  invalidateQueriesAfterConnectionRecovery,
  invalidateQueriesForDashboardEvent,
} = testDevice.invalidation;
const { queryClient } = testDevice;
const { sessionOverviewKeys } = testDevice.sessionOverview;
const { sessionKeys } = testDevice.sessionQueries;
const { timelineKeys } = testDevice.timelineQueries;

function sessionEvent(type: string, sessionId = "session-1"): DashboardStreamEvent {
  return {
    kind: "session_event",
    id: `stream-${type}`,
    occurred_at: "2026-05-14T00:00:00Z",
    event: {
      event_id: `event-${type}`,
      session_id: sessionId,
      turn_id: null,
      source: "runtime",
      type,
      time: "2026-05-14T00:00:00Z",
      payload: {},
    },
  };
}

function isInvalidated(queryKey: readonly unknown[]): boolean | undefined {
  return queryClient.getQueryState(queryKey)?.isInvalidated;
}

afterEach(() => {
  testDevice.invalidation.cancelOverviewRefresh();
  vi.useRealTimers();
  queryClient.clear();
});

test("a session event invalidates its session snapshots and every overview variant", async () => {
  const currentOverviewKey = [
    ...sessionOverviewKeys.all,
    { includeArchived: false, workspaceId: null },
  ] as const;
  const archivedOverviewKey = [
    ...sessionOverviewKeys.all,
    { includeArchived: true, workspaceId: null },
  ] as const;
  const workspaceOverviewKey = [
    ...sessionOverviewKeys.all,
    { includeArchived: false, workspaceId: "workspace-1" },
  ] as const;
  const affectedDetailKey = sessionKeys.detail("session-1");
  const affectedTimelineKey = timelineKeys.snapshot("session-1");
  const otherDetailKey = sessionKeys.detail("session-2");
  const otherTimelineKey = timelineKeys.snapshot("session-2");

  for (const key of [
    currentOverviewKey,
    archivedOverviewKey,
    workspaceOverviewKey,
    affectedDetailKey,
    affectedTimelineKey,
    otherDetailKey,
    otherTimelineKey,
  ]) {
    queryClient.setQueryData(key, {});
  }

  vi.useFakeTimers();
  await invalidateQueriesForDashboardEvent(sessionEvent("session.context_usage_updated"));
  await vi.advanceTimersByTimeAsync(250);
  expect(isInvalidated(currentOverviewKey)).toBe(false);
  await invalidateQueriesForDashboardEvent(sessionEvent("turn.started"));
  await vi.advanceTimersByTimeAsync(150);
  await invalidateQueriesForDashboardEvent(sessionEvent("turn.completed"));
  await vi.advanceTimersByTimeAsync(150);
  expect(isInvalidated(currentOverviewKey)).toBe(false);
  await vi.advanceTimersByTimeAsync(250);

  expect(isInvalidated(currentOverviewKey)).toBe(true);
  expect(isInvalidated(archivedOverviewKey)).toBe(true);
  expect(isInvalidated(workspaceOverviewKey)).toBe(true);
  expect(isInvalidated(affectedDetailKey)).toBe(true);
  expect(isInvalidated(affectedTimelineKey)).toBe(true);
  expect(isInvalidated(otherDetailKey)).toBe(false);
  expect(isInvalidated(otherTimelineKey)).toBe(false);
});

test("connection recovery invalidates mutable snapshots without expiring immutable or optimistic data", async () => {
  const sessionKey = sessionKeys.detail("session-1");
  const optimisticKey = sessionKeys.optimisticChat();
  for (const key of [sessionKey, optimisticKey]) {
    queryClient.setQueryData(key, {});
  }

  await invalidateQueriesAfterConnectionRecovery();

  expect(isInvalidated(sessionKey)).toBe(true);
  expect(isInvalidated(optimisticKey)).toBe(false);
});

test("dashboard query cleanup removes all cached queries", () => {
  queryClient.setQueryData(sessionKeys.detail("session-1"), {});

  clearDashboardQueries();

  expect(queryClient.getQueryCache().getAll()).toEqual([]);
});
