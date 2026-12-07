<script lang="ts">
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { useDeviceRuntime } from '../../device/context'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import { topicListOptions } from '../../features/bots/botTopicDetail.svelte'
  import { openBotView } from '../../features/bots/topicRoute'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import BotInlineTopicCard from './BotInlineTopicCard.svelte'
  let { chat }: { chat: BotChatController } = $props()
  const device = useDeviceRuntime()
  const topics = createInfiniteQuery(
    () => topicListOptions(device, chat.botId, chat.view.filter),
    () => device.queryClient,
  )
  const summary = $derived(topics.data?.pages[0])
</script>

<section class="min-h-0 flex-1 overflow-y-auto px-3 py-4 md:px-2">
  <header class="mb-4 flex items-center justify-between gap-2">
    <div class="flex rounded-chip bg-muted p-1">
      {#each ['all', 'todo'] as const as filter}
        <Button
          size="xs"
          variant="ghost"
          aria-pressed={chat.view.filter === filter}
          class={['rounded-chip', chat.view.filter === filter && 'bg-popover shadow-sm']}
          onclick={() => openBotView(chat.botId, { view: 'topics', filter: filter === 'todo' ? 'todo' : undefined }, true)}
        >
          {$t(filter === 'all' ? 'botTopics.all' : 'botTopics.todo')}
          {summary ? (filter === 'all' ? summary.total_count : summary.todo_topic_count) : ''}
        </Button>
      {/each}
    </div>
    <span class="text-xs text-muted-foreground">{$t('botTopics.recent')}</span>
  </header>
  {#if topics.error}<p role="alert">
      {topics.error.message}
      <Button variant="ghost" onclick={() => topics.refetch()}>{$t('common.retry')}</Button>
    </p>
  {:else if !summary}<p role="status">{$t('common.loading')}</p>
  {:else}
    <div class="space-y-2">
      {#each topics.data?.pages.flatMap((p) => p.topics) ?? [] as topic (topic.id)}
        <BotInlineTopicCard {topic} botName={chat.timeline.bot?.name ?? ''} />
      {:else}<p class="py-8 text-center text-sm text-muted-foreground">
          {$t(chat.view.filter === 'todo' ? 'botTopics.noTodos' : 'botTopics.empty')}
        </p>{/each}
    </div>
    {#if topics.hasNextPage}<Button
        variant="ghost"
        disabled={topics.isFetchingNextPage}
        onclick={() => topics.fetchNextPage()}
      >
        {$t('common.loadMore')}
      </Button>{/if}
    <p class="mt-5 text-center text-xs text-muted-foreground">{$t('botTopics.hint')}</p>
  {/if}
</section>
