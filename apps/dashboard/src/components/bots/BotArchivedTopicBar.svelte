<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import type { BotTopicSummary } from '../../api/types'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  let { topic, chat }: { topic: BotTopicSummary; chat: BotChatController } = $props()
</script>

<div class="m-2 flex items-center gap-3 rounded-panel border border-dashed bg-card p-3">
  <ArchiveIcon class="text-muted-foreground" />
  <div class="flex-1">
    <strong class="text-sm">{$t('botTopics.readOnly')}</strong>
    {#if topic.archived_at}<p class="text-xs text-muted-foreground">
        {$t('botTopics.archivedAt')}
        <MessageTime value={topic.archived_at} /><span class="hidden md:inline"> · {$t('botTopics.resumeHint')}</span>
      </p>{/if}
  </div>
  <Button size="sm" onclick={() => chat.updateTopic(topic, { status: 'open' })}>{$t('botTopics.reopen')}</Button>
</div>
