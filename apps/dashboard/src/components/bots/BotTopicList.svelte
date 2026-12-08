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
  import * as Tabs from '$lib/components/ui/tabs'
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
  const rows = $derived(topics.data?.pages.flatMap((p) => p.topics) ?? [])
  const archived = $derived(filter === 'archived')
  const groups = $derived((archived
    ? [{title: 'botTopics.archiveOrder' as const, rows}]
    : [
        {title: 'botTopics.pinned' as const, rows: rows.filter(topic => topic.pinned)},
        {title: 'botTopics.recent' as const, rows: rows.filter(topic => !topic.pinned)},
      ]).filter(group => group.rows.length))
  function select(filter: BotTopicFilter) {
    if (onselect) { sheetFilter = filter; return }
    return openBotView(chat.botId, { view: 'topics', filter: filter === 'open' ? undefined : filter }, true)
  }
</script>

<section class="min-h-0 flex-1 overflow-y-auto px-4 py-3 md:px-6 md:pt-10">
  {#if !onselect}<div class="mb-[18px] flex items-center justify-between gap-2"><h2 class="text-2xl font-semibold tracking-tight text-heading">{$t('botTopics.allTopics')}</h2><BotNewTopicButton botId={chat.botId} label onopen={open}/></div>{/if}
  <Tabs.Root value={filter} onValueChange={value => select(value as BotTopicFilter)} class="gap-0">
    <Tabs.List class="gap-1 bg-transparent p-0" aria-label={$t('botTopics.topics')}>
      {#each ['open', 'todo', 'archived'] as const as tab}
        <Tabs.Trigger value={tab} class="h-7 rounded-full px-3 text-[length:var(--text-13)] font-normal text-muted-foreground hover:bg-muted/60 hover:text-heading aria-selected:bg-muted aria-selected:font-medium aria-selected:text-heading">
          {$t(tab === 'open' ? 'botTopics.active' : tab === 'todo' ? 'botTopics.todoShort' : 'botTopics.archived')}
        </Tabs.Trigger>
      {/each}
    </Tabs.List>
    <Tabs.Content value={filter}>
      {#if onselect}
        <button class="mobile-row mt-2 w-full border-b text-left" onclick={() => onselect?.()}><ChatCircleIcon/><span class="flex-1">{$t('botTopics.stream')}</span><CaretRightIcon/></button>
      {/if}
      {#if topics.error}<p role="alert">
          {topics.error.message}
          <Button variant="ghost" onclick={() => topics.refetch()}>{$t('common.retry')}</Button>
        </p>
      {:else if !topics.data}<p role="status">{$t('common.loading')}</p>
      {:else}
        {#each groups as group, index (group.title)}
          <h3 class={['mb-1.5 text-xs font-medium text-muted-foreground', index ? 'mt-7' : 'mt-6']}>{$t(group.title)}</h3>
          <div class={onselect ? undefined : '-mx-3 flex flex-col gap-0.5'}>
            {#each group.rows as topic, i (topic.id)}
              <BotTopicActions {chat} {topic} mobile={!!onselect}>
                {#snippet children(trigger)}
                  {@const summary = topic.latest_reply?.summary ?? topic.root_summary}
                  <div class={['group relative flex flex-col', onselect
                    ? ['gap-1 py-3', i > 0 && 'before:absolute before:top-0 before:right-0 before:left-4 before:border-t before:border-border']
                    : 'gap-[3px] rounded-item px-3 py-2.5 hover:bg-muted/60 focus-within:bg-muted/60']}>
                    <div class="flex items-center gap-1.5">
                      <button class={['flex min-w-0 flex-1 items-center gap-1.5 text-left font-medium text-heading after:absolute after:inset-0', onselect ? 'text-[15px]' : 'text-sm']} onclick={() => open(topic.id)}>
                        <span class="w-2.5 shrink-0 text-muted-foreground">#</span><span class="truncate">{topic.title}</span>
                      </button>
                      {#if topic.open_todo_count}
                        <span class="flex h-[18px] shrink-0 items-center gap-1 rounded-full bg-muted px-1.5 text-xs tabular-nums text-heading" aria-label={$t('botTopics.todos',{n:topic.open_todo_count})}><CheckSquareIcon class="size-3"/>{topic.open_todo_count}</span>
                      {/if}
                      <div class="relative flex min-w-[52px] shrink-0 justify-end text-xs tabular-nums text-muted-foreground">
                        <time datetime={topic.archived_at ?? topic.last_activity_at} class={!onselect ? 'group-hover:invisible group-focus-within:invisible group-has-[[aria-expanded=true]]:invisible' : undefined}>{formatRelativeTime(topic.archived_at ?? topic.last_activity_at, $currentLocale)}</time>
                        {#if !onselect}<div class="pointer-events-none absolute right-0 top-1/2 flex -translate-y-1/2 opacity-0 group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100 group-has-[[aria-expanded=true]]:opacity-100">
                          {@render trigger()}
                        </div>{/if}
                      </div>
                    </div>
                    <div class={['flex min-w-0 items-center gap-1.5 pl-4 text-muted-foreground', onselect ? 'text-sm' : 'text-13']}>
                      <TopicActivity {topic} label/>
                      {#if topic.status === 'open' && topic.no_reply_message_id}
                        {@const id = topic.no_reply_message_id}
                        <button class="relative shrink-0 underline" disabled={chat.retrying.includes(id) || topic.work_status.kind !== 'idle'} onclick={() => chat.retry(id,topic.id)}>{$t('common.retry')}</button>
                        {#if chat.retryErrors[id]}<span role="alert">{chat.retryErrors[id]}</span>{/if}
                      {/if}
                      {#if summary && topic.status === 'open' && (topic.no_reply_message_id || topic.work_status.kind !== 'idle')}
                        <span aria-hidden="true">·</span>
                      {/if}
                      <span class="truncate">{summary}</span>
                    </div>
                  </div>
                {/snippet}
              </BotTopicActions>
            {/each}
          </div>
        {/each}
        {#if !rows.length}<p class="py-8 text-center text-sm text-muted-foreground">
              {$t(
                filter === 'todo'
                  ? 'botTopics.noTodos'
                  : archived
                    ? 'botTopics.emptyArchived'
                    : 'botTopics.emptyActive',
              )}
              {#if filter === 'open'}<span class="mt-1 block text-xs">{$t('botTopics.hint')}</span>{/if}
            </p>{/if}
        {#if topics.hasNextPage}<Button
            variant="ghost"
            disabled={topics.isFetchingNextPage}
            onclick={() => topics.fetchNextPage()}
          >
            {$t('common.loadMore')}
          </Button>{/if}
      {/if}
    </Tabs.Content>
  </Tabs.Root>
</section>
