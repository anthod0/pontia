import { isAbortError } from "../../api/errors";
import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import type { BotMessage, BotTodoFilter } from "../../api/types";
import { createQueries } from "@tanstack/svelte-query";
import type { DeviceRuntime } from "../../device/runtime";
import type { createBotDirectory } from "./botDirectory.svelte";

export function botTodosQuery(device: DeviceRuntime, botId: string, filter?: BotTodoFilter) {
  return {
    queryKey: ["bot-todos", botId, filter],
    queryFn: ({ signal }: { signal: AbortSignal }) => device.api.getBotTodos(botId, signal, filter),
  };
}

export function panelTodosQuery(device: DeviceRuntime, botId: string, topicId: string | null) {
  return {
    ...botTodosQuery(device, botId, topicId ? { topic_id: topicId } : { main_only: "true" }),
    staleTime: 15_000,
  };
}

export function createBotTodos(
  device: DeviceRuntime,
  directory: ReturnType<typeof createBotDirectory>,
) {
  const bots = $derived(directory.bots ?? []);
  const queries = createQueries(
    () => ({
      queries: bots.map((bot) => botTodosQuery(device, bot.bot_id)),
    }),
    () => device.queryClient,
  );
  const groups = $derived(bots.map((bot, i) => ({ bot, result: queries[i] })));
  return {
    get groups() {
      return groups;
    },
  };
}
export async function setBotTodo(
  device: DeviceRuntime,
  botId: string,
  id: string,
  open: boolean,
  updated?: (message: BotMessage) => void,
  failed?: () => void,
) {
  try {
    const message = await device.api.setBotTodo(botId, id, open);
    updated?.(message);
    void device.queryClient.invalidateQueries({ queryKey: ["bot-message-context", botId] });
    void device.queryClient.invalidateQueries({ queryKey: ["bot-bookmarks", botId] });
    if (!open && message.todo?.state === "done" && message.todo.by === "user") {
      toast.success(translate("bots.todoCancelled"), {
        id: message.id,
        duration: 6000,
        action: {
          label: translate("common.undo"),
          onClick: () => void setBotTodo(device, botId, id, true, updated, failed),
        },
      });
    }
  } catch (failure) {
    if (!isAbortError(failure))
      toast.error(failure instanceof Error ? failure.message : String(failure), { duration: 6000 });
    failed?.();
  } finally {
    void device.queryClient.invalidateQueries({ queryKey: ["bot-topics", botId] });
    void device.queryClient.invalidateQueries({ queryKey: ["bot-todos", botId] });
    void device.queryClient.invalidateQueries({ queryKey: ["bot-summary", botId] });
  }
}
