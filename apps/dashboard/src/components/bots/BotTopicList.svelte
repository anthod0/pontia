<script lang="ts">
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { useDeviceRuntime } from '../../device/context'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import { topicListOptions } from '../../features/bots/botTopicDetail.svelte'
  import { openBotView } from '../../features/bots/topicRoute'
  import { currentLocale, t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import TopicActivity from './TopicActivity.svelte'
  import BotNewTopicButton from './BotNewTopicButton.svelte'
  import ChatCircleIcon from 'phosphor-svelte/lib/ChatCircleIcon'
  import CheckSquareIcon from 'phosphor-svelte/lib/CheckSquareIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import type { BotTopicFilter } from '../../api/types'
  import BotTopicActions from './BotTopicActions.svelte'
  import { formatRelativeTime } from '$lib/format'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  let { chat, onselect, initialFilter = 'open' }: { chat: BotChatController; initialFilter?: BotTopicFilter; onselect?: (id?: string) => void } = $props()
  let sheetFilter = $derived(initialFilter)
  const filter = $derived(onselect ? sheetFilter : chat.view.filter)
  function open(id: string) {
    if (onselect) onselect(id)
    else void openBotView(chat.botId, {topic:id})
  }
  const device = useDeviceRuntime()
  const topics = createInfiniteQuery(
    () => topicListOptions(device, chat.botId, filter),
    () => device.queryClient,
  )
  const summary = $derived(topics.data?.pages[0])
  const rows = $derived(topics.data?.pages.flatMap((p) => p.topics) ?? [])
  const archived = $derived(filter === 'archived')
  const pinned = $derived(rows.filter((t) => t.pinned).length)
  function select(filter: 'open' | 'todo' | 'archived') {
    if (onselect) { sheetFilter = filter; return }
    return openBotView(chat.botId, { view: 'topics', filter: filter === 'open' ? undefined : filter }, true)
  }
</script>

<section class="min-h-0 flex-1 overflow-y-auto px-4 py-3 md:px-6 md:pt-10">
  {#if !onselect}<div class="mb-3 flex items-center justify-between gap-2"><h2 class="text-2xl font-semibold tracking-tight text-heading">{$t('botTopics.allTopics')}</h2><BotNewTopicButton botId={chat.botId} label onopen={open}/></div>{/if}
  <header class="mb-2 border-b">
    <div class="flex items-center gap-4">
      {#each ['open', 'todo', 'archived'] as const as tab}
        <Button
          size="xs"
          variant="ghost"
          aria-pressed={filter === tab}
          class={['rounded-none border-b-2 border-transparent px-1 py-4 text-muted-foreground', filter === tab && 'border-heading text-heading']}
          onclick={() => select(tab)}
        >
          {$t(
            tab === 'open'
              ? 'botTopics.active'
              : tab === 'archived'
                ? 'botTopics.archived'
                : 'botTopics.todoShort',
          )}
          <span class="text-xs text-muted-foreground">{summary
            ? tab === 'open'
              ? summary.open_count
              : tab === 'todo'
                ? summary.todo_topic_count
                : summary.archived_count
            : ''}</span>
        </Button>
      {/each}
    </div>
  </header>
  {#if onselect}
    <button class="mobile-row w-full border-b text-left" onclick={() => onselect?.()}><ChatCircleIcon/><span class="flex-1">{$t('botTopics.stream')}</span><CaretRightIcon/></button>
  {/if}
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
        {:else if !archived && (!i || i === pinned)}<h3
            class="pb-1 pt-4 text-xs font-semibold text-muted-foreground"
          >
            {$t(!i && pinned ? 'botTopics.pinned' : 'botTopics.recent')}
            {!i && pinned
              ? topics.hasNextPage && pinned === rows.length
                ? ''
                : pinned
              : (filter === 'todo' ? summary.todo_topic_count : summary.open_count) - pinned}
          </h3>{/if}
        <BotTopicActions {chat} {topic} mobile={!!onselect}>
          {#snippet children(trigger)}
            <div class="group relative flex min-h-16 flex-col justify-center gap-1 border-b border-border/70 px-2 hover:bg-muted/60 focus-within:bg-muted/60">
              <div class="flex items-center gap-2">
                <button class="flex min-w-0 flex-1 items-center gap-1 text-left text-sm font-semibold text-heading after:absolute after:inset-0" onclick={() => open(topic.id)}>
                  <span class="text-muted-foreground">#</span><span class="truncate">{topic.title}</span>
                  {#if topic.pinned}<PushPinIcon class="size-3 shrink-0 text-muted-foreground"/>{/if}
                </button>
                <span class="flex items-center gap-2 text-xs text-muted-foreground">
                  {#if topic.open_todo_count}<span class="flex items-center gap-1 text-heading" aria-label={$t('botTopics.todos',{n:topic.open_todo_count})}><CheckSquareIcon/>{topic.open_todo_count}</span>{/if}
                  <span class="flex items-center gap-1" aria-label={$t('botTopics.replies',{n:topic.reply_count})}><ChatCircleIcon/>{topic.reply_count}</span>
                </span>
                <div class="relative flex w-16 shrink-0 justify-end text-xs text-muted-foreground">
                  <time datetime={topic.archived_at ?? topic.last_activity_at} class={!onselect ? 'group-hover:invisible group-focus-within:invisible' : undefined}>{formatRelativeTime(topic.archived_at ?? topic.last_activity_at, $currentLocale)}</time>
                  {#if !onselect}<div class="pointer-events-none absolute right-0 top-1/2 flex -translate-y-1/2 opacity-0 group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100">
                    <Button variant="ghost" size="icon-xs" aria-label={$t(topic.pinned ? 'botTopics.unpin' : 'botTopics.pin')} onclick={() => chat.updateTopic(topic,{pinned:!topic.pinned})}><PushPinIcon weight={topic.pinned ? 'fill' : 'regular'}/></Button>
                    {@render trigger()}
                  </div>{/if}
                </div>
              </div>
              <div class="flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
                <TopicActivity {topic} label/>
                {#if topic.status === 'open' && topic.no_reply_message_id}
                  {@const id = topic.no_reply_message_id}
                  <button class="relative shrink-0 underline" disabled={chat.retrying.includes(id) || topic.work_status.kind !== 'idle'} onclick={() => chat.retry(id,topic.id)}>{$t('common.retry')}</button>
                  {#if chat.retryErrors[id]}<span role="alert">{chat.retryErrors[id]}</span>{/if}
                {/if}
                <span class="truncate">{topic.latest_reply?.summary ?? topic.root_summary}</span>
              </div>
            </div>
          {/snippet}
        </BotTopicActions>
      {:else}<p class="py-8 text-center text-sm text-muted-foreground">
          {$t(
            filter === 'todo'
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
    {#if archived || (filter === 'open' && summary.archived_count > 0)}
      <div class="mt-4 text-center">
        <Button variant="ghost" size="sm" onclick={() => select(archived ? 'open' : 'archived')}>
          {archived ? $t('botTopics.backOpen') : $t('botTopics.viewArchived', { n: summary.archived_count })}
        </Button>
      </div>{/if}
    <p class="mt-5 text-center text-xs text-muted-foreground">{$t('botTopics.hint')}</p>
  {/if}
</section>
