import { tick } from "svelte";
import { toast } from "svelte-sonner";
import { copyText } from "$lib/copyText";
import { translate } from "$lib/i18n";
import type { DeviceRuntime } from "../../device/runtime";
import type { BotTopicSummary } from "../../api/types";

export function createTopicCommands(
  device: DeviceRuntime,
  botId: string,
  botPath: () => string,
  onUpdated?: (topic: BotTopicSummary) => void,
  onReopen?: (id: string) => void,
) {
  let renaming = $state.raw<BotTopicSummary | null>(null);
  function invalidateTopicViews() {
    return Promise.all(
      ["bot-topics", "bot-todos", "bot-message-search", "bot-message-context"].map((key) =>
        device.queryClient.invalidateQueries({ queryKey: [key, botId] }),
      ),
    );
  }
  async function updateTopic(
    topic: BotTopicSummary,
    patch: Partial<Pick<BotTopicSummary, "title" | "status" | "pinned">>,
  ) {
    try {
      const { topic: updated } = await device.api.updateBotTopic(botId, topic.id, patch);
      onUpdated?.(updated);
      await invalidateTopicViews();
      if (patch.status === "archived")
        toast.success(translate("botTopics.didArchive", { title: updated.title }), {
          duration: 5000,
          description: updated.open_todo_count
            ? translate("botTopics.remaining", { n: updated.open_todo_count })
            : undefined,
          action: {
            label: translate("botTopics.undo"),
            onClick: () => void updateTopic(updated, { status: "open" }),
          },
        });
      else if (patch.status === "open") {
        toast(translate("botTopics.reopened", { title: updated.title }));
        await tick();
        onReopen?.(topic.id);
      } else if (patch.title) toast(translate("botTopics.renamed", { title: updated.title }));
      else
        toast(
          translate(
            updated.pinned
              ? updated.status === "archived"
                ? "botTopics.pinnedArchived"
                : "botTopics.pinned"
              : "botTopics.unpinned",
          ),
        );
      return true;
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
      return false;
    }
  }
  return {
    updateTopic,
    invalidateTopicViews,
    get renaming() {
      return renaming;
    },
    rename(topic: BotTopicSummary | null) {
      renaming = topic;
    },
    async copyTopicLink(id: string) {
      const url = new URL(botPath(), window.location.origin);
      url.search = new URLSearchParams({ topic: id }).toString();
      if (await copyText(url.href)) toast.success(translate("common.copied"));
      else toast.error(translate("files.copyFailed"));
    },
  };
}
