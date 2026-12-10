<script lang="ts">
  import type { BotTopicSummary } from '../../api/types'
  import { t } from '$lib/i18n'
  import { openBotView } from '../../features/bots/topicRoute'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import CheckSquareIcon from 'phosphor-svelte/lib/CheckSquareIcon'
  import BotTopicStatus from './BotTopicStatus.svelte'

  let { topic }: { topic: BotTopicSummary } = $props()
</script>

<button
  type="button"
  class="inline-flex w-fit max-w-full items-center gap-2 whitespace-nowrap rounded-item bg-muted px-2.5 py-1.5 text-xs text-muted-foreground transition-colors hover:bg-border hover:text-heading focus-visible:ring-2 focus-visible:ring-ring"
  onclick={() => openBotView(topic.bot_id, { topic: topic.id })}
>
  <BotTopicStatus {topic} />
  <strong class="min-w-0 truncate font-medium text-heading"># {topic.title}</strong>
  <span class="border-l border-border pl-2">{$t('botTopics.replies', { n: topic.reply_count })}</span>
  {#if topic.open_todo_count}
    <span class="inline-flex items-center gap-1 border-l border-border pl-2 text-primary">
      <CheckSquareIcon class="size-3.5" /><span aria-hidden="true">{topic.open_todo_count}</span><span class="sr-only">{$t('botTopics.todos', { n: topic.open_todo_count })}</span>
    </span>
  {/if}
  <CaretRightIcon class="size-3 shrink-0" />
</button>
