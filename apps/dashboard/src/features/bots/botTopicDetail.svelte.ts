import type {
  BotMessage,
  BotTopicFilter,
  BotTopicListPage,
  BotTopicSummary,
  BotTopicMessagesPage,
} from "../../api/types";
import { compareBotEntries } from "$lib/botTimeline.svelte";
import { createQuery, createInfiniteQuery, type InfiniteData } from "@tanstack/svelte-query";
import type { DeviceRuntime } from "../../device/runtime";

export function topicListOptions(device: DeviceRuntime, botId: string, filter: BotTopicFilter) {
  return {
    queryKey: ["bot-topics", botId, "list", filter],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam, signal }: { pageParam: string | undefined; signal: AbortSignal }) =>
      device.api.listBotTopics(botId, filter, pageParam, signal),
    getNextPageParam: (page: Awaited<ReturnType<typeof device.api.listBotTopics>>) =>
      page.next_before,
  };
}

function topicDetailKey(botId: string, topic: string | null, around?: string) {
  return ["bot-topics", botId, "detail", topic, around];
}

export function createBotTopicDetail(
  device: DeviceRuntime,
  botId: string,
  active: () => string | null,
) {
  let focus = $state<{ topic: string; message: string } | null>(null);
  $effect(() => {
    if (active() !== focus?.topic) focus = null;
  });
  const query = createInfiniteQuery(
    () => {
      const topic = active();
      const around = focus && focus.topic === topic ? focus.message : undefined;
      return {
        queryKey: topicDetailKey(botId, topic, around),
        enabled: !!topic,
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
          device.api.getBotTopicMessages(
            botId,
            topic!,
            pageParam ? { before: pageParam } : around ? { around } : {},
            signal,
          ),
        getNextPageParam: (page) => page.next_before,
      };
    },
    () => device.queryClient,
  );
  const pages = $derived(query.data?.pages ?? []);
  const entries = $derived(
    pages
      .toReversed()
      .flatMap((page) => page.entries)
      .filter((entry) => entry.membership !== "root"),
  );
  // An around page can end before the reply that recovered an older failure.
  const windowEnd = $derived(
    focus && entries.some((row) => "session_id" in row) ? entries.at(-1) : undefined,
  );
  const laterReply = createQuery(
    () => {
      const end = windowEnd;
      const topic = active();
      return {
        queryKey: ["bot-topics", botId, "later-reply", topic, end?.id],
        enabled:
          !!topic &&
          !!end &&
          !!pages[0]?.topic.latest_reply &&
          compareBotEntries(pages[0].topic.latest_reply, end) > 0,
        queryFn: async ({ signal }) => {
          let before: string | undefined;
          do {
            const page = await device.api.getBotTopicMessages(botId, topic!, { before }, signal);
            const reply = page.entries.findLast(
              (row) =>
                row.membership === "reply" &&
                row.kind === "bot_reply" &&
                row.status === "normal" &&
                !row.failure,
            );
            if (reply && compareBotEntries(reply, end!) > 0) return reply;
            if (!page.entries.length || compareBotEntries(page.entries[0], end!) <= 0) break;
            before = page.next_before ?? undefined;
          } while (before);
          return null;
        },
      };
    },
    () => device.queryClient,
  );
  function updateActivity(topicId: string, patch: Pick<BotTopicSummary, "work_status">) {
    const client = device.queryClient;
    const detailKey = ["bot-topics", botId, "detail", topicId];
    const listKey = ["bot-topics", botId, "list"];
    // A snapshot requested before this event can still be in flight.
    for (const queryKey of [detailKey, listKey]) {
      for (const query of client.getQueryCache().findAll({ queryKey, fetchStatus: "fetching" })) {
        const filter = { queryKey: query.queryKey, exact: true };
        void client.cancelQueries(filter);
        void client.invalidateQueries(filter);
      }
    }
    client.setQueriesData<InfiniteData<BotTopicMessagesPage>>(
      { queryKey: detailKey },
      (data) =>
        data && {
          ...data,
          pages: data.pages.map((page) => ({ ...page, topic: { ...page.topic, ...patch } })),
        },
    );
    client.setQueriesData<InfiniteData<BotTopicListPage>>(
      { queryKey: listKey },
      (data) =>
        data && {
          ...data,
          pages: data.pages.map((page) => ({
            ...page,
            topics: page.topics.map((topic) =>
              topic.id === topicId ? { ...topic, ...patch } : topic,
            ),
          })),
        },
    );
  }
  return {
    seed(topic: BotTopicSummary) {
      device.queryClient.setQueryData<InfiniteData<BotTopicMessagesPage>>(
        topicDetailKey(botId, topic.id),
        (existing) =>
          existing ?? {
            pages: [{ topic, root_message: null, entries: [], next_before: null }],
            pageParams: [undefined],
          },
      );
    },
    locate(message: string) {
      const topic = active();
      if (topic) focus = { topic, message };
    },
    showLatest() {
      focus = null;
    },
    get laterSuccessfulReply() {
      return windowEnd ? laterReply.data : null;
    },
    get focused() {
      return !!focus;
    },
    updateActivity,
    query,
    received(topicId: string, message: BotMessage) {
      device.queryClient.setQueriesData<InfiniteData<BotTopicMessagesPage>>(
        { queryKey: ["bot-topics", botId, "detail", topicId] },
        (data) => {
          if (!data?.pages.length) return data;
          const exists = data.pages.some((page) =>
            page.entries.some((entry) => entry.id === message.id),
          );
          const isRoot = data.pages[0].root_message?.id === message.id;
          if (exists || isRoot) {
            return {
              ...data,
              pages: data.pages.map((page) => ({
                ...page,
                root_message: isRoot ? message : page.root_message,
                entries: page.entries.map((entry) =>
                  entry.membership !== undefined && entry.id === message.id
                    ? { ...message, membership: entry.membership }
                    : entry,
                ),
              })),
            };
          }
          const [latest, ...older] = data.pages;
          // An update to an older, unloaded member needs its original position and membership from the API.
          const last = latest.entries.at(-1);
          if (
            last &&
            (message.created_at < last.created_at ||
              (message.created_at === last.created_at && message.id < last.id))
          )
            return data;
          return {
            ...data,
            pages: [
              { ...latest, entries: [...latest.entries, { ...message, membership: "reply" }] },
              ...older,
            ],
          };
        },
      );
    },
    get topic() {
      return pages[0]?.topic;
    },
    get root() {
      return pages[0]?.root_message;
    },
    get entries() {
      return entries;
    },
  };
}
