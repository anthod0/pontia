import type { DeviceRuntime } from "../../device/runtime";
import type { Bot } from "../../api/types";
import { forgetLastPage } from "$lib/lastPage";
import { showErrorToast } from "$lib/errorToast";

export async function setArchived(device: DeviceRuntime, id: string, archived: boolean) {
  const bot = await device.api.setBotArchived(id, archived);
  const cache = device.queryClient;
  await cache.cancelQueries({ queryKey: ["bots"] });
  if (archived) {
    forgetLastPage(device.id, { kind: "bot", id });
    cache.setQueryData<Bot[]>(["bots"], (rows) => rows?.filter((row) => row.bot_id !== id));
  }
  cache.setQueryData<Bot[]>(["bots", "all"], (rows) =>
    rows?.map((row) => (row.bot_id === id ? bot : row)),
  );
  await Promise.all(
    [["bots"], [device.id, "schedules"], [device.id, "triggers"], ["bot-summary", id]].map(
      (queryKey) => cache.invalidateQueries({ queryKey }),
    ),
  );
}

export function unarchiveBot(device: DeviceRuntime, id: string) {
  return setArchived(device, id, false).catch((error) => showErrorToast(error));
}
