import {
  createInfiniteQuery,
  createMutation,
  createQuery,
  keepPreviousData,
} from "@tanstack/svelte-query";
import type { MemoryEdit, MemoryKind } from "../api/types";
import type { DeviceRuntime } from "../device/runtime";

export function createMemoryQueries(device: DeviceRuntime) {
  const memoryKeys = {
    all: [device.id, "memory"] as const,
    semantic: [device.id, "memory", "semantic"] as const,
    list: (query: string, kind?: MemoryKind) => [...memoryKeys.all, "list", query, kind] as const,
  };

  function createMemoriesQuery(query: () => string, kind: () => MemoryKind | undefined) {
    return createInfiniteQuery(
      () => ({
        queryKey: memoryKeys.list(query(), kind()),
        queryFn: ({ pageParam, signal }) =>
          device.api.listMemories(
            { q: query() || undefined, kind: kind(), cursor: pageParam },
            { signal },
          ),
        initialPageParam: undefined as string | undefined,
        getNextPageParam: (page) => page.next_cursor ?? undefined,
        placeholderData: keepPreviousData,
      }),
      () => device.queryClient,
    );
  }

  function createConnectionsQuery() {
    return createQuery(
      () => ({
        queryKey: [...memoryKeys.all, "connections"],
        queryFn: ({ signal }) => device.api.getMemoryConnections({ signal }),
      }),
      () => device.queryClient,
    );
  }

  function createEditMutation() {
    return createMutation(
      () => ({
        mutationFn: (edit: MemoryEdit) => device.api.editMemory(edit),
        onSuccess: () => device.queryClient.invalidateQueries({ queryKey: memoryKeys.all }),
      }),
      () => device.queryClient,
    );
  }

  return {
    createConnectionsQuery,
    createEditMutation,
    memoryKeys,
    createMemoriesQuery,
  };
}
