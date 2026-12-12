<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { Skeleton } from '$lib/components/ui/skeleton'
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
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import { entryText, plainLine } from '$lib/botQuote'
  import type { BotEntry, BotTopicFilter } from '../../api/types'
  import BotTopicActions from './BotTopicActions.svelte'
  import { formatRelativeTime } from '$lib/format'
  import * as Tabs from '$lib/components/ui/tabs'
  type TopicListChat = Pick<BotChatController, 'botId' | 'jumpTo' | 'updateTopic' | 'rename' | 'copyTopicLink'> & Partial<Pick<BotChatController, 'view'>>
  let { chat, latest, onselect, initialFilter = 'open' }: { chat: TopicListChat; latest?: BotEntry; initialFilter?: BotTopicFilter; onselect?: (id?: string) => void } = $props()
  let sheetFilter = $derived(initialFilter)
  const filter = $derived(onselect ? sheetFilter : chat.view?.filter ?? initialFilter)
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
  const streamActive = $derived(chat.view?.mode === 'stream')
  const preview = $derived(latest && 'content' in latest ? plainLine(latest.kind === 'peer_message' ? latest.content : entryText(latest)) : '')
  let list: HTMLElement
  let revealed = $state(false)
  $effect(() => {
    if (!onselect || revealed || !chat.view?.topic || filter !== initialFilter) return
    if (rows.some(topic => topic.id === chat.view?.topic)) {
      list.querySelector<HTMLElement>('[aria-current="page"]')?.scrollIntoView({block:'nearest'})
      revealed = true
    } else if (topics.hasNextPage && !topics.isFetching && !topics.isError) {
      void topics.fetchNextPage()
    }
  })
  const archived = $derived(filter === 'archived')
  const groups = $derived((archived
    ? [{title: 'botTopics.archiveOrder' as const, rows}]
    : onselect && filter === 'todo'
      ? [{title: 'botTopics.withTodos' as const, rows}]
      : [
        {title: 'botTopics.pinned' as const, rows: rows.filter(topic => topic.pinned)},
        {title: 'botTopics.recent' as const, rows: rows.filter(topic => !topic.pinned)},
      ]).filter(group => group.rows.length))
  function select(filter: BotTopicFilter) {
    if (onselect) { sheetFilter = filter; return }
    return openBotView(chat.botId, { view: 'topics', filter: filter === 'open' ? undefined : filter }, true)
  }
</script>

<section bind:this={list} class={['min-h-0 flex-1 overflow-y-auto', onselect ? 'px-2' : 'px-4 py-3 md:px-6 md:pt-10']}>
  {#if !onselect}<div class="mb-[18px] flex items-center justify-between gap-2"><h2 class="text-2xl font-semibold tracking-tight text-heading">{$t('botTopics.allTopics')}</h2><BotNewTopicButton botId={chat.botId} onopen={open}/></div>{/if}
  <Tabs.Root value={filter} onValueChange={value => select(value as BotTopicFilter)} class="gap-0">
    <Tabs.List class={['gap-1 bg-transparent p-0', onselect && 'ml-2 h-11']} aria-label={$t('botTopics.topics')}>
      {#each ['open', 'todo', 'archived'] as const as tab}
        <Tabs.Trigger value={tab} class={['h-7 rounded-full px-3 text-[length:var(--text-13)] font-normal text-muted-foreground hover:bg-muted/60 hover:text-heading aria-selected:bg-muted aria-selected:text-heading', onselect && 'h-[30px] min-h-0! flex-none before:absolute before:inset-x-0 before:-inset-y-[7px]']}>
          {$t(tab === 'open' ? 'botTopics.active' : tab === 'todo' ? 'botTopics.todoShort' : 'botTopics.archived')}
        </Tabs.Trigger>
      {/each}
    </Tabs.List>
    <Tabs.Content value={filter}>
      {#if onselect}
        <button class={['mt-2 flex w-full flex-col gap-1 rounded-item px-2 py-2.5 text-left active:bg-muted/60', streamActive && 'bg-muted']} aria-current={streamActive ? 'page' : undefined} onclick={() => onselect?.()}>
          <span class="flex w-full items-center gap-1.5"><ChatCircleIcon class="size-3.5 text-muted-foreground"/>
            <span class="min-w-0 flex-1 text-[15px] font-medium text-heading">{$t('botTopics.stream')}</span>
            {#if latest}<time class="text-xs tabular-nums text-muted-foreground" datetime={latest.created_at}>{formatRelativeTime(latest.created_at, $currentLocale)}</time>{/if}
          </span>
          {#if preview}<span class="w-full truncate pl-5 text-[13.5px] text-muted-foreground">{preview}</span>{/if}
        </button>
      {/if}
      {#if topics.error}<ErrorToast message={topics.error} retry={() => topics.refetch()} />
      {:else if !topics.data}
        <div role="status" aria-label={$t('botTopics.loadingTopics')} class={onselect ? 'mt-[18px] px-2' : 'mt-6'}>
          <Skeleton class="mb-1.5 h-4 w-16"/>
          {#each ['w-2/5', 'w-1/2', 'w-1/3', 'w-2/5'] as width}
            <div class="flex flex-col gap-1 py-2.5" aria-hidden="true">
              <div class="flex h-5 items-center gap-1.5">
                <Skeleton class="size-3"/><Skeleton class={['h-3.5', width]}/>
                <Skeleton class="ml-auto h-3 w-10"/>
              </div>
              <div class={['flex h-5 items-center', onselect ? 'pl-5' : 'pl-4']}>
                <Skeleton class="h-3 w-3/5"/>
              </div>
            </div>
          {/each}
        </div>
      {:else}
        {#each groups as group, index (group.title)}
          <h3 class={['mb-1.5 text-xs font-medium text-muted-foreground', onselect ? 'mt-[18px] px-2' : index ? 'mt-7' : 'mt-6']}>{$t(group.title)}</h3>
          <div class={onselect ? undefined : '-mx-3 flex flex-col gap-0.5'}>
            {#each group.rows as topic (topic.id)}
              <BotTopicActions {chat} {topic} mobile={!!onselect}>
                {#snippet children(trigger)}
                  {@const summary = topic.latest_reply?.summary ?? topic.root_summary}
                  <div class={['group relative flex flex-col', onselect
                    ? ['gap-1 rounded-item px-2 py-2.5 active:bg-muted/60', chat.view?.topic === topic.id && 'bg-muted']
                    : 'gap-[3px] rounded-item px-3 py-2.5 hover:bg-muted/60 focus-within:bg-muted/60']}>
                    <div class="flex items-center gap-1.5">
                      <button class={['flex min-w-0 flex-1 items-center gap-1.5 text-left font-medium text-heading after:absolute after:inset-0', onselect ? 'min-h-0! text-[15px]' : 'text-sm']} aria-current={onselect && chat.view?.topic === topic.id ? 'page' : undefined} onclick={() => open(topic.id)}>
                        <span class={['shrink-0 text-muted-foreground', onselect ? 'w-3.5' : 'w-2.5']}>#</span><span class="truncate">{topic.title}</span>{#if onselect && topic.pinned}<PushPinIcon class="size-3 shrink-0 text-muted-foreground"/>{/if}
                      </button>
                      {#if topic.open_todo_count}
                        <span class="flex h-[18px] shrink-0 items-center gap-1 rounded-full bg-primary/14 px-1.5 text-xs tabular-nums text-primary" aria-label={$t('botTopics.todos',{n:topic.open_todo_count})}><CheckSquareIcon class="size-3"/>{topic.open_todo_count}</span>
                      {/if}
                      <div class="relative flex min-w-[52px] shrink-0 justify-end text-xs tabular-nums text-muted-foreground">
                        <time datetime={topic.archived_at ?? topic.last_activity_at} class={!onselect ? 'group-hover:invisible group-focus-within:invisible group-has-[[aria-expanded=true]]:invisible' : undefined}>{formatRelativeTime(topic.archived_at ?? topic.last_activity_at, $currentLocale)}</time>
                        {#if !onselect}<div class="pointer-events-none absolute right-0 top-1/2 flex -translate-y-1/2 opacity-0 group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100 group-has-[[aria-expanded=true]]:opacity-100">
                          {@render trigger()}
                        </div>{/if}
                      </div>
                    </div>
                    <div class={['flex min-w-0 items-center gap-1.5 text-muted-foreground', onselect ? 'pl-5 text-[13.5px]' : 'pl-4 text-13']}>
                      <TopicActivity {topic} label/>
                      {#if summary && topic.status === 'open' && topic.work_status.kind !== 'idle'}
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
