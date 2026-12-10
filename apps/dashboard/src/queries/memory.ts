import {
  createInfiniteQuery,
  createMutation,
  createQuery,
  keepPreviousData,
} from "@tanstack/svelte-query";
import type { MemoryEdit, MemoryKind, ReplaceUserFileInput } from "../api/types";
import type { DeviceRuntime } from "../device/runtime";

export function createMemoryQueries(device: DeviceRuntime) {
  const memoryKeys = {
    all: [device.id, "memory"] as const,
    list: (query: string, kind?: MemoryKind) => [...memoryKeys.all, "list", query, kind] as const,
    user: () => [...memoryKeys.all, "user"] as const,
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

  function createUserFileQuery() {
    return createQuery(
      () => ({
        queryKey: memoryKeys.user(),
        queryFn: ({ signal }) => device.api.getUserFile({ signal }),
      }),
      () => device.queryClient,
    );
  }

  function createReplaceUserFileMutation() {
    return createMutation(
      () => ({
        mutationFn: (input: ReplaceUserFileInput) => device.api.replaceUserFile(input),
        onSuccess: (user) => device.queryClient.setQueryData(memoryKeys.user(), user),
      }),
      () => device.queryClient,
    );
  }

  function createGraphQuery() {
    return createQuery(
      () => ({
        queryKey: [...memoryKeys.all, "graph"],
        queryFn: ({ signal }) => device.api.getMemoryGraph({ signal }),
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
    createGraphQuery,
    createEditMutation,
    memoryKeys,
    createMemoriesQuery,
    createUserFileQuery,
    createReplaceUserFileMutation,
  };
}
