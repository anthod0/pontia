import { createInfiniteQuery } from "@tanstack/svelte-query";
import type { DeviceRuntime } from "../../device/runtime";
import { topicListOptions } from "./botTopicDetail.svelte";

export function managementTopics(device: DeviceRuntime, botId: string, kind: "open" | "archived") {
  const query = createInfiniteQuery(
    () => topicListOptions(device, botId, kind),
    () => device.queryClient,
  );
  $effect(() => {
    if (query.isSuccess && query.hasNextPage && !query.isFetching) void query.fetchNextPage();
  });
  const rows = $derived(query.data?.pages.flatMap((page) => page.topics) ?? []);
  return {
    query,
    get rows() {
      return rows;
    },
  };
}
