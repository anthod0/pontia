import type { DeviceRuntime } from "../../device/runtime";
import type { BotMessage } from "../../api/types";

export function botBookmarksQuery(device: DeviceRuntime, botId: string) {
  return {
    queryKey: ["bot-bookmarks", botId],
    queryFn: ({ signal }: { signal: AbortSignal }) => device.api.getBotBookmarks(botId, signal),
  };
}

export async function setBotBookmark(
  device: DeviceRuntime,
  botId: string,
  id: string,
  marked: boolean,
) {
  const message = await device.api.setBotBookmark(botId, id, marked);
  const { queryKey } = botBookmarksQuery(device, botId);
  if (!marked) {
    device.queryClient.setQueryData<BotMessage[]>(queryKey, (items) =>
      items?.filter((item) => item.id !== id),
    );
  }
  void device.queryClient.invalidateQueries({ queryKey });
  void device.queryClient.invalidateQueries({ queryKey: ["bot-message-context", botId] });
  return message;
}
