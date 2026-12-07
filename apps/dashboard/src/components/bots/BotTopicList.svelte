<script lang="ts">
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { useDeviceRuntime } from '../../device/context'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import { topicListOptions } from '../../features/bots/botTopicDetail.svelte'
  import { openBotView } from '../../features/bots/topicRoute'
  import { currentLocale, t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import BotTopicNoReply from './BotTopicNoReply.svelte'
  import BotTopicActions from './BotTopicActions.svelte'
  import { formatRelativeTime } from '$lib/format'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import BotTopicStatus from './BotTopicStatus.svelte'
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

<section class="min-h-0 flex-1 overflow-y-auto px-4 py-3 md:px-6">
  <header class="mb-2 border-b">
    <div class="flex items-center gap-4">
      {#each ['open', 'todo', 'archived'] as const as filter}
        <Button
          size="xs"
          variant="ghost"
          aria-pressed={chat.view.filter === filter}
          class={['rounded-none border-b-2 border-transparent px-1 py-4 text-muted-foreground', chat.view.filter === filter && 'border-heading text-heading']}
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
    <div>
      {#each rows as topic, i (topic.id)}
        {#if !i && archived}<h3 class="text-xs text-muted-foreground">
            {$t('botTopics.archived')}
            {summary.archived_count} · {$t('botTopics.archiveOrder')}
          </h3>
        {:else if pinned && !archived && (!i || i === pinned)}<h3
            class="pb-1 pt-4 text-xs font-semibold text-muted-foreground"
          >
            {$t(!i ? 'botTopics.pinned' : 'botTopics.recent')}
            {!i
              ? topics.hasNextPage && pinned === rows.length
                ? ''
                : pinned
              : (chat.view.filter === 'todo' ? summary.todo_topic_count : summary.open_count) - pinned}
          </h3>{/if}
        <div class="border-b border-border/70 py-1">
          <div class="group flex items-center">
            <button type="button" class="min-w-0 flex-1 space-y-1 rounded-item px-2 py-2.5 text-left hover:bg-muted/60 focus-visible:ring-2 focus-visible:ring-ring" onclick={() => openBotView(chat.botId, { topic: topic.id })}>
              <span class="flex items-baseline gap-2">
                <strong class="min-w-0 flex-1 truncate text-sm font-semibold text-heading"><span class="text-muted-foreground">#</span> {topic.title}</strong>
                {#if topic.pinned}<PushPinIcon class="size-3 shrink-0 text-muted-foreground" />{/if}
                <time datetime={topic.archived_at ?? topic.last_activity_at} class="shrink-0 text-xs text-muted-foreground">
                  {formatRelativeTime(topic.archived_at ?? topic.last_activity_at, $currentLocale)}
                </time>
              </span>
              <span class="block truncate text-sm text-muted-foreground">{topic.latest_reply?.summary ?? topic.root_summary}</span>
              <span class="flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
                <BotTopicStatus {topic} /> · {$t('botTopics.messages', { n: topic.message_count })}
                {#if topic.open_todo_count} · {$t('botTopics.todos', { n: topic.open_todo_count })}{/if}
              </span>
            </button>
            <div class="shrink-0 md:opacity-0 md:group-hover:opacity-100 md:group-focus-within:opacity-100">
              <BotTopicActions {chat} {topic} mobile={isMobileShell()} />
            </div>
          </div>
          <BotTopicNoReply {chat} {topic} />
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
