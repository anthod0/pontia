import { isAbortError } from "../../api/errors";
import { SvelteMap } from "svelte/reactivity";
import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import type { DeviceRuntime } from "../../device/runtime";
import type { BotMessage } from "../../api/types";

export function botBookmarksQuery(device: DeviceRuntime, botId: string) {
  return {
    queryKey: ["bot-bookmarks", botId],
    queryFn: ({ signal }: { signal: AbortSignal }) => device.api.getBotBookmarks(botId, signal),
  };
}

async function setBotBookmark(device: DeviceRuntime, botId: string, id: string, marked: boolean) {
  const message = await device.api.setBotBookmark(botId, id, marked);
  const { queryKey } = botBookmarksQuery(device, botId);
  if (!marked) {
    device.queryClient.setQueryData<BotMessage[]>(queryKey, (items) =>
      items?.filter((item) => item.id !== id),
    );
  }
  void device.queryClient.invalidateQueries({ queryKey });
  void device.queryClient.invalidateQueries({ queryKey: ["bot-message-context", botId] });
  void device.queryClient.invalidateQueries({ queryKey: ["bot-todos", botId] });
  return message;
}

export function createBookmarkActions(
  device: DeviceRuntime,
  updated?: (message: BotMessage) => void,
) {
  // Undo creates a new server timestamp. Keep the restored row at its previous position.
  const restored = new SvelteMap<string, { saved: string; original: string }>();
  function orderTime(botId: string, item: BotMessage) {
    const prior = restored.get(botId + ":" + item.id);
    return prior && prior.saved === item.bookmarked_at
      ? prior.original
      : (item.bookmarked_at ?? "");
  }

  async function change(
    botId: string,
    id: string,
    marked: boolean,
    undo = false,
    restoreTime?: string,
  ) {
    const key = ["bot-bookmarks", botId];
    const previous = undo
      ? device.queryClient.getQueryData<BotMessage[]>(key)?.find((item) => item.id === id)
      : undefined;
    const original = previous && orderTime(botId, previous);
    try {
      const message = await setBotBookmark(device, botId, id, marked);
      updated?.(message);
      if (restoreTime && message.bookmarked_at)
        restored.set(botId + ":" + id, { saved: message.bookmarked_at, original: restoreTime });
      else restored.delete(botId + ":" + id);
      if (!marked && undo)
        toast.success(translate("bots.bookmarkRemoved"), {
          duration: 6000,
          action: {
            label: translate("common.undo"),
            onClick: () => void change(botId, id, true, false, original),
          },
        });
    } catch (error) {
      if (!isAbortError(error))
        toast.error(error instanceof Error ? error.message : String(error), { duration: 6000 });
    }
  }

  return { orderTime, change };
}
