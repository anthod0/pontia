<script lang="ts">
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { useDeviceRuntime } from '../../device/context'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import { topicListOptions } from '../../features/bots/botTopicDetail.svelte'
  import { openBotView } from '../../features/bots/topicRoute'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import BotTopicNoReply from './BotTopicNoReply.svelte'
  import BotTopicActions from './BotTopicActions.svelte'
  import BotInlineTopicCard from './BotInlineTopicCard.svelte'
  let { chat }: { chat: BotChatController } = $props()
  const device = useDeviceRuntime()
  const topics = createInfiniteQuery(
    () => topicListOptions(device, chat.botId, chat.view.filter),
    () => device.queryClient,
  )
  const summary = $derived(topics.data?.pages[0])
  const rows = $derived(topics.data?.pages.flatMap((p) => p.topics) ?? [])
  const archived = $derived(chat.view.filter === 'archived')
  const pinned = $derived(rows.filter((t) => t.pinned).length)
  function select(filter: 'open' | 'todo' | 'archived') {
    return openBotView(chat.botId, { view: 'topics', filter: filter === 'open' ? undefined : filter }, true)
  }
</script>

<section class="min-h-0 flex-1 overflow-y-auto px-3 py-4 md:px-2">
  <header class="mb-4 flex items-center justify-between gap-2">
    <div class="flex w-full rounded-chip bg-muted p-1 md:w-fit">
      {#each ['open', 'todo', 'archived'] as const as filter}
        <Button
          size="xs"
          variant="ghost"
          aria-pressed={chat.view.filter === filter}
          class={['flex-1 rounded-chip md:flex-auto', chat.view.filter === filter && 'bg-popover shadow-sm']}
          onclick={() => select(filter)}
        >
          {$t(
            filter === 'open'
              ? 'botTopics.active'
              : filter === 'archived'
                ? 'botTopics.archived'
                : isMobileShell()
                  ? 'botTopics.todoShort'
                  : 'botTopics.todo',
          )}
          {summary
            ? filter === 'open'
              ? summary.open_count
              : filter === 'todo'
                ? summary.todo_topic_count
                : summary.archived_count
            : ''}
        </Button>
      {/each}
    </div>
  </header>
  {#if topics.error}<p role="alert">
      {topics.error.message}
      <Button variant="ghost" onclick={() => topics.refetch()}>{$t('common.retry')}</Button>
    </p>
  {:else if !summary}<p role="status">{$t('common.loading')}</p>
  {:else}
    <div class="space-y-2">
      {#each rows as topic, i (topic.id)}
        {#if !i && archived}<h3 class="text-xs text-muted-foreground">
            {$t('botTopics.archived')}
            {summary.archived_count} · {$t('botTopics.archiveOrder')}
          </h3>
        {:else if pinned && !archived && (!i || i === pinned)}<h3
            class="pt-2 text-xs font-semibold text-muted-foreground"
          >
            {$t(!i ? 'botTopics.pinned' : 'botTopics.recent')}
            {!i
              ? topics.hasNextPage && pinned === rows.length
                ? ''
                : pinned
              : (chat.view.filter === 'todo' ? summary.todo_topic_count : summary.open_count) - pinned}
          </h3>{/if}
        <div class="group relative">
          <BotInlineTopicCard {topic} botName={chat.timeline.bot?.name ?? ''} />
          <div class="absolute right-2 top-1 md:opacity-0 md:group-hover:opacity-100 md:group-focus-within:opacity-100">
            <BotTopicActions {chat} {topic} mobile={isMobileShell()} />
          </div>
          <BotTopicNoReply {chat} {topic} />
          {#if archived}<Button
              class="absolute bottom-2 right-3"
              size="xs"
              variant="outline"
              onclick={() => chat.updateTopic(topic, { status: 'open' })}
            >
              {$t('botTopics.reopen')}
            </Button>{/if}
        </div>
      {:else}<p class="py-8 text-center text-sm text-muted-foreground">
          {$t(
            chat.view.filter === 'todo'
              ? 'botTopics.noTodos'
              : archived
                ? 'botTopics.emptyArchived'
                : 'botTopics.empty',
          )}
        </p>{/each}
    </div>
    {#if topics.hasNextPage}<Button
        variant="ghost"
        disabled={topics.isFetchingNextPage}
        onclick={() => topics.fetchNextPage()}
      >
        {$t('common.loadMore')}
      </Button>{/if}
    {#if archived || (chat.view.filter === 'open' && summary.archived_count > 0)}
      <div class="mt-4 text-center">
        <Button variant="ghost" size="sm" onclick={() => select(archived ? 'open' : 'archived')}>
          {archived ? $t('botTopics.backOpen') : $t('botTopics.viewArchived', { n: summary.archived_count })}
        </Button>
      </div>{/if}
    <p class="mt-5 text-center text-xs text-muted-foreground">{$t('botTopics.hint')}</p>
  {/if}
</section>
