<script lang="ts">
  import type { Snippet } from 'svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon'
  import CountedTabsList from '$lib/components/CountedTabsList.svelte'
  import { Button } from '$lib/components/ui/button'
  import * as Collapsible from '$lib/components/ui/collapsible'
  import * as Empty from '$lib/components/ui/empty'
  import * as Tabs from '$lib/components/ui/tabs'
  import { t } from '$lib/i18n'
  import type { Bot, BotMessage } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { botTodosQuery } from '../../features/bots/botTodos.svelte'
  import BotBookmarks from './BotBookmarks.svelte'
  import BotTodoScope from './BotTodoScope.svelte'
  import ResolvedTodos from './ResolvedTodos.svelte'

  let { bot, topicId, topicTitle, active = true, scope = $bindable(), expanded = $bindable(false), list = $bindable(), mobile = false, pending, onjump, oncontext, onreopen, bookmarkOrderTime, onbookmarkchange }: {
    bot: Bot
    topicId: string | null
    topicTitle?: string
    list: string
    active?: boolean
    expanded?: boolean
    scope: string | null
    mobile?: boolean
    pending: Snippet<[BotMessage[], boolean]>
    onjump: (message: BotMessage, bookmark?: boolean) => void
    oncontext: (id: string) => void
    onreopen: (id: string) => void
    bookmarkOrderTime: (item: BotMessage) => string
    onbookmarkchange: (id: string, marked: boolean, undo: boolean) => Promise<void>
  } = $props()
  const device = useDeviceRuntime()
  const todos = createQuery(() => ({ ...botTodosQuery(device, bot.bot_id, scope), enabled: active, staleTime: 0 }), () => device.queryClient)
  const bookmarks = createQuery(() => ({
    enabled: active,
    queryKey: ['bot-bookmarks', bot.bot_id],
    queryFn: ({ signal }) => device.api.getBotBookmarks(bot.bot_id, signal),
  }), () => device.queryClient)
  let removing = $state<string[]>([])
  const all = $derived(bookmarks.data?.filter(item => !removing.includes(item.id))
    .sort((a, b) => bookmarkOrderTime(b).localeCompare(bookmarkOrderTime(a)) || b.id.localeCompare(a.id)))
  const items = $derived(scope ? all?.filter(item => item.topics?.some(topic => topic.id === scope)) : all)
  async function remove(id: string) {
    removing.push(id)
    try { await onbookmarkchange(id, false, true) }
    finally { removing = removing.filter(item => item !== id) }
  }
</script>

<Tabs.Root bind:value={list} class="min-w-0 gap-3">
  <div class={['flex flex-wrap items-center gap-1', mobile && 'sticky top-0 z-10 bg-popover py-2 mr-10']}>
    <CountedTabsList label={$t('bots.messagesPanel')} onPopover={mobile} tabs={[
      { value: 'todo', label: $t('bots.todos'), count: todos.data?.open.length },
      { value: 'bookmarks', label: $t('bots.bookmarks'), count: items?.length },
    ]} />
    {#if topicId}<BotTodoScope {topicId} {topicTitle} botName={bot.name} bind:scope />{/if}
  </div>
  <Tabs.Content value="todo">
    {#if todos.error}
      <p role="alert">{todos.error.message} <Button variant="ghost" size="xs" onclick={() => todos.refetch()}>{$t('common.retry')}</Button></p>
    {:else if todos.data}
      {#if todos.data.open.length}{@render pending(todos.data.open, !scope)}
      {:else}<Empty.Root class="min-h-0 p-6"><Empty.Header>
        <Empty.Media variant="icon"><CheckCircleIcon /></Empty.Media>
        <Empty.Title>{$t('bots.noTodos')}</Empty.Title>
      </Empty.Header></Empty.Root>{/if}
      {#if todos.data.recently_resolved.length}
        <Collapsible.Root bind:open={expanded} class="mt-3 border-t pt-2">
          <Collapsible.Trigger class="flex w-full items-center gap-1 rounded-item py-2 text-left text-xs font-medium text-muted-foreground hover:bg-muted">
            <CaretRightIcon class={expanded ? 'rotate-90' : undefined} /> {$t('bots.resolved')} {todos.data.recently_resolved.length}
          </Collapsible.Trigger>
          <Collapsible.Content>
            <ResolvedTodos groups={[{bot, items: todos.data.recently_resolved}]} onjump={(_, item) => onjump(item)} oncontext={(_, item) => oncontext(item.id)} onreopen={(_, item) => onreopen(item.id)} />
          </Collapsible.Content>
        </Collapsible.Root>
      {/if}
    {:else}<p role="status">{$t('common.loading')}</p>{/if}
  </Tabs.Content>
  <Tabs.Content value="bookmarks">
    {#if bookmarks.error}
      <p role="alert">{bookmarks.error.message} <Button variant="ghost" size="xs" onclick={() => bookmarks.refetch()}>{$t('common.retry')}</Button></p>
    {:else if !items}<p role="status">{$t('common.loading')}</p>
    {:else if items.length}
      <BotBookmarks {bot} {items} showTopics={!scope} {mobile} onjump={item => onjump(item, true)} onremove={remove} />
    {:else}
      <Empty.Root class="min-h-0 p-6"><Empty.Header>
        <Empty.Media variant="icon"><BookmarkSimpleIcon /></Empty.Media>
        {#if scope && all?.length}
          <Empty.Title>{$t('bots.noTopicBookmarks')}</Empty.Title>
          <Empty.Description>{$t('bots.bookmarkHint')}</Empty.Description>
          <Button variant="outline" size="sm" onclick={() => scope = null}>{$t('bots.viewAllBookmarks', { n: all.length })}</Button>
        {:else}
          <Empty.Title>{$t('bots.noBookmarks')}</Empty.Title>
          <Empty.Description>{$t('bots.bookmarkHint')}</Empty.Description>
        {/if}
      </Empty.Header></Empty.Root>
    {/if}
  </Tabs.Content>
</Tabs.Root>
