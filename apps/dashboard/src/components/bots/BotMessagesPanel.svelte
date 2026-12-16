<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import TodoReply from './TodoReply.svelte'
  import type { ComponentProps, Snippet } from 'svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon'
  import BotMessageTabs from './BotMessageTabs.svelte'
  import { Button } from '$lib/components/ui/button'
  import ResolvedTodoSection from './ResolvedTodoSection.svelte'
  import * as Empty from '$lib/components/ui/empty'
  import * as Tabs from '$lib/components/ui/tabs'
  import { t } from '$lib/i18n'
  import type { Bot, BotMessage } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { panelTodosQuery } from '../../features/bots/botTodos.svelte'
  import { botBookmarksQuery } from '../../features/bots/botBookmarks'
  import MarkedMessage, { type Mark, type FileLinkSession } from './MarkedMessage.svelte'
  import ResolvedTodos from './ResolvedTodos.svelte'

  let { delivery, bot, topicId, active = true, expanded = $bindable(false), list = $bindable(), mobile = false, fileLinkSession, replyBox, replyTriggerId, onreply, onquote, onjump, oncontext, ontodochange, bookmarkOrderTime, onbookmarkchange }: {
    delivery: ComponentProps<typeof TodoReply>['delivery']
    bot: Bot
    topicId: string | null
    list: string
    active?: boolean
    expanded?: boolean
    mobile?: boolean
    replyBox?: Snippet<[BotMessage]>
    fileLinkSession?: FileLinkSession
    replyTriggerId?: string
    onreply: (item: BotMessage, triggerId: string) => void
    onquote: (item: BotMessage) => void
    onjump: (message: BotMessage, bookmark?: boolean) => void
    oncontext: (id: string) => void
    ontodochange: (id: string, open: boolean) => void | Promise<void>
    bookmarkOrderTime: (item: BotMessage) => string
    onbookmarkchange: (id: string, marked: boolean, undo: boolean) => Promise<void>
  } = $props()
  let bookmarkTopic = $derived(active ? topicId : null)
  const device = useDeviceRuntime()
  const todos = createQuery(() => ({ ...panelTodosQuery(device, bot.bot_id, topicId), enabled: active }), () => device.queryClient)
  const bookmarks = createQuery(() => ({
    enabled: active && list === 'bookmarks',
    ...botBookmarksQuery(device, bot.bot_id),
  }), () => device.queryClient)
  const all = $derived(bookmarks.data?.slice()
    .sort((a, b) => bookmarkOrderTime(b).localeCompare(bookmarkOrderTime(a)) || b.id.localeCompare(a.id)))
  const items = $derived(bookmarkTopic ? all?.filter(item => item.topics?.some(topic => topic.id === bookmarkTopic)) : all)
</script>

{#snippet messageRow(item: BotMessage, mark: Mark)}
  <MarkedMessage {fileLinkSession} {bot} {item} {mark} showTopics={mark === 'bookmark' ? !bookmarkTopic : !topicId}
    onstate={() => mark === 'bookmark' ? onbookmarkchange(item.id, false, true) : ontodochange(item.id, mark === 'resolved')}
    onjump={() => onjump(item, mark === 'bookmark')} oncontext={() => oncontext(item.id)}
    onreply={triggerId => onreply(item, triggerId)} onquote={() => onquote(item)} {replyBox} {replyTriggerId}>
    {#snippet inlineReply()}<TodoReply message={item} {delivery} />{/snippet}
  </MarkedMessage>
{/snippet}

<Tabs.Root bind:value={list} class={['min-w-0 gap-3', mobile && 'isolate [&_.marked-row]:scroll-mt-14']}>
  <div class={['flex flex-wrap items-center gap-1', mobile && 'sticky top-0 z-10 bg-popover py-2 pr-12']}>
    <BotMessageTabs todos={todos.data?.open.length} bookmarks={items?.length} onPopover={mobile} />
  </div>
  <Tabs.Content value="todo">
    {#if todos.error}
      <ErrorToast message={todos.error} retry={() => todos.refetch()} />
    {:else if todos.data}
      {#if todos.data.open.length}{#each todos.data.open as item (item.id)}{@render messageRow(item, 'todo')}{/each}
      {:else}<Empty.Root class="min-h-0 p-6"><Empty.Header>
        <Empty.Media variant="icon"><CheckCircleIcon /></Empty.Media>
        <Empty.Title>{$t('bots.noTodos')}</Empty.Title>
      </Empty.Header></Empty.Root>{/if}
      {#if todos.data.recently_resolved.length}
        <ResolvedTodoSection bind:expanded count={todos.data.recently_resolved.length}>
          <ResolvedTodos groups={[{bot, items: todos.data.recently_resolved}]}>
            {#snippet row(_, item)}{@render messageRow(item, 'resolved')}{/snippet}
          </ResolvedTodos>
        </ResolvedTodoSection>
      {/if}
    {:else}<LoadingRows />{/if}
  </Tabs.Content>
  <Tabs.Content value="bookmarks">
    {#if bookmarks.error}
      <ErrorToast message={bookmarks.error} retry={() => bookmarks.refetch()} />
    {:else if !items}<LoadingRows />
    {:else if items.length}
      {#each items as item (item.id)}{@render messageRow(item, 'bookmark')}{/each}
    {:else}
      <Empty.Root class="min-h-0 p-6"><Empty.Header>
        <Empty.Media variant="icon"><BookmarkSimpleIcon /></Empty.Media>
        {#if bookmarkTopic && all?.length}
          <Empty.Title>{$t('bots.noTopicBookmarks')}</Empty.Title>
          <Empty.Description>{$t('bots.bookmarkHint')}</Empty.Description>
          <Button variant="outline" size="sm" onclick={() => bookmarkTopic = null}>{$t('bots.viewAllBookmarks', { n: all.length })}</Button>
        {:else}
          <Empty.Title>{$t('bots.noBookmarks')}</Empty.Title>
          <Empty.Description>{$t('bots.bookmarkHint')}</Empty.Description>
        {/if}
      </Empty.Header></Empty.Root>
    {/if}
  </Tabs.Content>
</Tabs.Root>
