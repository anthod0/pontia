import { createQueries, createQuery } from "@tanstack/svelte-query";
import type { BotSummary } from "../../api/types";
import type { DeviceRuntime } from "../../device/runtime";
import { openBotChatStream } from "../../services/botChatStream";

export function createBotList(device: DeviceRuntime, enabled = () => true) {
  return createQuery(
    () => ({
      queryKey: ["bots"],
      enabled: enabled(),
      queryFn: ({ signal }) => device.api.listBots(signal),
    }),
    () => device.queryClient,
  );
}

export function createBotDirectory(
  device: DeviceRuntime,
  previewingTopics?: (botId: string) => boolean,
) {
  const directory = createBotDirectoryData(device);
  const botIds = $derived(
    (directory.bots ?? [])
      .map((bot) => bot.bot_id)
      .sort()
      .join(","),
  );
  $effect(() => {
    const close = botIds
      .split(",")
      .filter(Boolean)
      .map((id) =>
        openBotChatStream(
          device,
          id,
          (update) => {
            if (update.type !== "typing" && previewingTopics?.(id)) {
              void device.queryClient.invalidateQueries({ queryKey: ["bot-topics", id, "list"] });
            }
            if (update.type === "typing" || update.type === "topic_activity") return;
            void device.queryClient.invalidateQueries({ queryKey: ["bot-todos", id] });
            void device.queryClient.invalidateQueries({ queryKey: ["bot-bookmarks", id] });
            const query = { queryKey: ["bot-summary", id] };
            // Invalidation alone can reuse an initial request that predates this update.
            void device.queryClient
              .cancelQueries(query)
              .then(() => device.queryClient.invalidateQueries(query));
          },
          () => {},
        ),
      );
    return () => close.forEach((stop) => stop());
  });
  return directory;
}

export function createBotDirectoryData(device: DeviceRuntime) {
  const bots = createBotList(device);
  const ordered = $derived(bots.data && device.botOrder.sorted(bots.data));
  $effect(() => {
    if (bots.data) device.botOrder.prune(bots.data);
  });
  const summaries = createQueries(
    () => ({
      queries: (ordered ?? []).map((bot) => ({
        queryKey: ["bot-summary", bot.bot_id],
        queryFn: async ({ signal }: { signal: AbortSignal }): Promise<BotSummary> => {
          const { entries, file_link_session, status, open_todo_count, main_open_todo_count } =
            await device.api.getBotMessages(bot.bot_id, { limit: 1 }, signal);
          return {
            latest: entries.at(-1),
            file_link_session,
            status,
            open_todo_count,
            main_open_todo_count,
          };
        },
      })),
    }),
    () => device.queryClient,
  );
  let reloading = $state<string | null>(null);
  async function reload(id: string) {
    reloading = id;
    try {
      await device.api.reloadBot(id);
    } finally {
      reloading = null;
    }
  }
  const data = $derived(summaries.map((query) => query.data));
  return {
    get listError() {
      return bots.error;
    },
    get error() {
      return bots.error ?? summaries.find((query) => query.error)?.error;
    },
    get pending() {
      return bots.isPending || summaries.some((query) => query.isPending);
    },
    get bots() {
      return ordered;
    },
    get summaries() {
      return data;
    },
    get hasOpenTodos() {
      return data.some((summary) => (summary?.open_todo_count ?? 0) > 0);
    },
    get reloading() {
      return reloading;
    },
    move(source: string, target: string, after: boolean) {
      if (ordered) device.botOrder.move(ordered, source, target, after);
    },
    retry() {
      if (bots.error) void bots.refetch();
      for (const summary of summaries) if (summary.error) void summary.refetch();
    },
    reload,
  };
}
