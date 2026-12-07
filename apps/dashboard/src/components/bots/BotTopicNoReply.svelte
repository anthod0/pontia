<script lang="ts">
  import type { BotTopicSummary } from '../../api/types'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  let { chat, topic }: { chat: BotChatController; topic: BotTopicSummary } = $props()
  const id = $derived(topic.no_reply_message_id)
</script>

{#if topic.status === 'open' && id}
  <div class="flex flex-wrap items-center gap-2 px-2 text-sm text-muted-foreground" role="status">
    {$t('botTopics.noReply')}
    <Button variant="outline" size="xs" disabled={chat.retrying.includes(id) || topic.work_status.kind !== 'idle'} onclick={() => chat.retry(id!, topic.id)}>
      {$t('common.retry')}
    </Button>
    {#if chat.retryErrors[id]}<span role="alert">{chat.retryErrors[id]}</span>{/if}
  </div>
{/if}
