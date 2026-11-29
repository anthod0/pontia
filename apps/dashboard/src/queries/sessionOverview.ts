import {
  createInfiniteQuery,
  infiniteQueryOptions,
  type InfiniteData,
} from "@tanstack/svelte-query";

import type { SessionOverviewView, SessionView } from "../api/types";
import type { DeviceRuntime } from "../device/runtime";
import type { SidebarSessionScope } from "../stores/sidebarSessionFilter";

type PageParam = string | null;

export type SessionOverviewSnapshot = {
  pinned: SessionView[];
  active: SessionView[];
  list: SessionView[];
  archived: SessionView[];
  nextCursor: string | null;
};

export function snapshotSessionOverview(
  data: InfiniteData<SessionOverviewView, unknown> | undefined,
): SessionOverviewSnapshot {
  const visible = (session: SessionView) => session.ownership?.application_id !== "schedule";
  const first = data?.pages[0];
  const listById = new Map<string, SessionView>();
  for (const page of data?.pages ?? []) {
    for (const session of page.groups.list?.sessions ?? []) {
      if (visible(session)) listById.set(session.session_id, session);
    }
  }
  return {
    pinned: first?.groups.pinned?.sessions.filter(visible) ?? [],
    active: first?.groups.active?.sessions.filter(visible) ?? [],
    list: [...listById.values()],
    archived: first?.groups.archived?.sessions.filter(visible) ?? [],
    nextCursor: data?.pages.at(-1)?.groups.list?.next_cursor ?? null,
  };
}
// The overview API scopes only list; active is complete and remains global.
export function recentActiveSessions(
  overview: SessionOverviewSnapshot,
  workspaceId: string,
): SessionView[] {
  return workspaceId
    ? overview.active.filter((session) => session.workspace_id === workspaceId)
    : overview.active;
}

export function recentSessions(
  overview: SessionOverviewSnapshot,
  workspaceId: string,
  scope: SidebarSessionScope,
): SessionView[] {
  const active = recentActiveSessions(overview, workspaceId);
  const activeIds = new Set(active.map((session) => session.session_id));
  const sessions =
    scope === "active"
      ? active
      : [...active, ...overview.list.filter((session) => !activeIds.has(session.session_id))];
  return sessions.filter((session) => !session.pinned_at);
}

export function createSessionOverview(device: DeviceRuntime) {
  const listLimit = 50;

  const sessionOverviewKeys = {
    all: [device.id, "sessions", "overview"] as const,
  };

  function sessionOverviewOptions(includeArchived: boolean, workspaceId: string | undefined) {
    return infiniteQueryOptions({
      queryKey: [
        ...sessionOverviewKeys.all,
        { includeArchived, workspaceId: workspaceId ?? null },
      ] as const,
      queryFn: ({ pageParam, signal }) =>
        device.api.getSessionOverview(
          {
            sections: pageParam
              ? ["list"]
              : includeArchived
                ? ["pinned", "active", "list", "archived"]
                : ["pinned", "active", "list"],
            limit: listLimit,
            workspaceId,
            ...(pageParam ? { cursor: pageParam } : {}),
          },
          { signal },
        ),
      initialPageParam: null as PageParam,
      getNextPageParam: (lastPage) => lastPage.groups.list?.next_cursor ?? undefined,
    });
  }

  function createSessionOverviewQuery(
    includeArchived = false,
    workspaceId: () => string | undefined = () => undefined,
  ) {
    return createInfiniteQuery(
      () => sessionOverviewOptions(includeArchived, workspaceId()),
      () => device.queryClient,
    );
  }

  function invalidateSessionOverview(): Promise<void> {
    return device.queryClient.invalidateQueries({ queryKey: sessionOverviewKeys.all });
  }

  function clearSessionOverviewQuery(): void {
    void device.queryClient.cancelQueries({ queryKey: sessionOverviewKeys.all });
    device.queryClient.removeQueries({ queryKey: sessionOverviewKeys.all });
  }
  return {
    sessionOverviewKeys,
    createSessionOverviewQuery,
    invalidateSessionOverview,
    clearSessionOverviewQuery,
  };
}
