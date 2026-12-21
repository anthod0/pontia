<script lang="ts">
  import BotTriggerEvent from './BotTriggerEvent.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { tick, untrack, type Snippet } from 'svelte'
  import { get } from 'svelte/store'
  import { createVirtualizer } from '@tanstack/svelte-virtual'
  import { t, currentLocale } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import ScrollToBottomButton from '../chat/ScrollToBottomButton.svelte'
  import BotPeerExchange from './BotPeerExchange.svelte'
  import { groupBotFeedRows, type TriggerGroup, type PeerExchange } from './botFeedRows'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import type { Bot, BotMessage, BotNotice, BotTopicMessageEntry, BotWorkflowEntry } from '../../api/types'
  let {
    chat,
    row,
    bots, workflowRow,
    noticeRow,
    mobile,
    bottomInset,
    root = $bindable(),
  }: {
    bots?: Bot[]
    chat: BotChatController
    row: Snippet<[BotMessage]>
    noticeRow: Snippet<[BotNotice[]]>
    workflowRow: Snippet<[BotWorkflowEntry]>
    mobile: boolean
    bottomInset: number
    root?: HTMLElement
  } = $props()
  const detail = $derived(chat.detail)
  const topic = $derived(detail.topic)
  const context = $derived(detail.entries.filter((entry): entry is BotTopicMessageEntry => entry.membership === 'context'))
  const earlierContext = $derived(
    context.filter(
      (entry) =>
        detail.root &&
        (entry.created_at < detail.root.created_at ||
          (entry.created_at === detail.root.created_at && entry.id < detail.root.id)),
    ),
  )
  const laterContext = $derived(context.slice(earlierContext.length))
  const replies = $derived(chat.topicEntries.filter((entry) => (entry.membership === 'reply' || entry.membership === undefined) && chat.isEntryVisible(entry)))
  type TopicRow =
    | { kind: 'notice'; key: string; notices: BotNotice[] }
    | { kind: 'trigger_group'; key: string; group: TriggerGroup }
    | { kind: 'workflow'; key: string; entry: BotWorkflowEntry }
    | { kind: 'message'; key: string; entry: BotMessage }
    | { kind: 'peer_exchange'; key: string; exchange: PeerExchange }
    | { kind: 'date'; key: string; date: Date }
    | { kind: 'contextEnd' | 'heading'; key: string }

  let groupKeys = new Set<string>()
  const rows = $derived.by(() => {
    const result: TopicRow[] = []
    if (!topic) return result
    if (detail.root) {
      for (const entry of [...earlierContext, detail.root, ...laterContext]) {
        result.push({ kind: 'message', key: chat.rowKey(entry.id), entry })
      }
      result.push({ kind: 'contextEnd', key: 'contextEnd' }, { kind: 'heading', key: 'heading' })
    }
    let previousDate: string | undefined
    for (const entry of groupBotFeedRows<BotTopicMessageEntry | BotWorkflowEntry>(replies, groupKeys)) {
      const date = new Date(entry.kind === 'trigger_group' ? entry.events[0].created_at : entry.kind === 'peer_exchange' ? entry.messages[0].created_at : entry.kind === 'notice_group' ? entry.notices[0].created_at : entry.created_at)
      if (previousDate && previousDate !== date.toDateString()) {
        result.push({ kind: 'date', key: 'date-' + date.toDateString(), date })
      }
      previousDate = date.toDateString()
      if (entry.kind === 'peer_exchange') result.push({ kind: 'peer_exchange', key: entry.id, exchange: entry })
      else if (entry.kind === 'trigger_group') result.push({ kind: 'trigger_group', key: entry.id, group: entry })
      else if (entry.kind === 'workflow') result.push({ kind: 'workflow', key: entry.id, entry })
      else if (entry.kind !== 'notice_group') result.push({ kind: 'message', key: chat.rowKey(entry.id), entry })
      else result.push({ kind: 'notice', key: entry.id, notices: entry.notices })
    }
    return result
  })

  const virtualizer = createVirtualizer<HTMLElement, HTMLDivElement>({
    count: 0,
    getScrollElement: () => root ?? null,
    estimateSize: () => 72,
    overscan: 5,
    gap: 14,
    anchorTo: 'end',
    scrollEndThreshold: 64,
  })
  const items = $derived($virtualizer.getVirtualItems())
  const totalSize = $derived($virtualizer.getTotalSize())
  let pinned = $state(true)
  let headerHeight = $state(0)
  let topInset = $state(0)
  let height = $state(0)
  let lastTop = 0
  let firstKey: string | undefined

  $effect.pre(() => {
    const list = rows
    groupKeys = new Set(list.filter(row => row.kind === 'trigger_group' || row.kind === 'peer_exchange' || row.kind === 'notice').map(row => row.key))
    const scrollMargin = topInset
    const paddingStart = 16 + (detail.query.hasNextPage ? headerHeight + 14 : 0)
    const paddingEnd = 16 + (mobile ? bottomInset : 0)
    const followOnAppend = !chat.view.message && !detail.focused
    if (!root) return
    const oldFirst = firstKey
    firstKey = list[0]?.key
    const prepended = mobile && oldFirst && firstKey !== oldFirst && list.some(item => item.key === oldFirst)
    // Preserve the first visible row while the prepended rows settle to their measured heights.
    const offset = root.scrollTop
    const anchor = prepended && !pinned ? get(virtualizer).getVirtualItemForOffset(offset + scrollMargin) : undefined
    const anchorIndex = anchor ? list.findIndex(item => item.key === anchor.key) : -1
    const scrollPaddingStart = anchor ? anchor.start - offset : 0
    untrack(() => get(virtualizer).setOptions({
      count: list.length,
      getItemKey: index => list[index].key,
      scrollMargin,
      scrollPaddingStart,
      paddingStart,
      paddingEnd,
      followOnAppend,
    }))
    if (anchorIndex >= 0) void tick().then(() => get(virtualizer).scrollToIndex(anchorIndex, { align: 'start' }))
  })

  $effect(() => {
    if (totalSize && height && !chat.view.message && !detail.focused && pinned) {
      void tick().then(() => {
        if (root?.isConnected && !chat.view.message && !detail.focused && pinned) get(virtualizer).scrollToEnd()
      })
    }
  })

  function measure(node: HTMLDivElement) {
    get(virtualizer).measureElement(node)
    return { destroy: () => get(virtualizer).measureElement(null) }
  }

  export function followSend() {
    pinned = true
    detail.showLatest()
    marked = null
    if (chat.view.message) {
      located = chat.view.message
      clearMessageLocation()
    }
    get(virtualizer).scrollToEnd()
  }

  function clearMessageLocation() {
    const url = new URL(page.url)
    url.searchParams.delete('message')
    void goto(url, { replaceState: true, keepFocus: true, noScroll: true, state: page.state })
  }

  function loadOlder() {
    pinned = false
    void detail.query.fetchNextPage()
  }

  function scroll() {
    if (!root) return
    const top = root.scrollTop
    if (root.scrollHeight - root.clientHeight - top <= 64) pinned = true
    else if (top < lastTop) pinned = false
    if (top < lastTop && top < 64 && detail.query.hasNextPage && !detail.query.isFetching) {
      loadOlder()
    }
    lastTop = top
  }
  let marked = $state<string | null>(null)
  let located: string | null = null
  $effect(() => {
    const id = chat.view.message
    if (!id) {
      located = null
      return
    }
    if (!root || !topic || detail.query.isFetching || detail.query.error || id === located) return
    const index = rows.findIndex(item => item.key === chat.rowKey(id) || (item.kind === 'trigger_group' && item.group.events.some(e => e.id === id)) || (item.kind === 'peer_exchange' && item.exchange.messages.some(m => m.id === id)) || (item.kind === 'notice' && item.notices.some(n => n.id === id)))
    if (index < 0) {
      untrack(() => detail.locate(id))
      return
    }
    pinned = false
    located = id
    marked = id
    void tick().then(() => {
      if (marked !== id || !root?.isConnected || page.url.searchParams.get('message') !== id) return
      get(virtualizer).scrollToIndex(index, { align: 'center' })
      clearMessageLocation()
    })
  })
  $effect(() => {
    if (!marked) return
    const timer = setTimeout(() => (marked = null), 2000)
    return () => clearTimeout(timer)
  })
</script>

<div class="relative flex min-h-0 flex-1 flex-col">
  <div bind:this={root} bind:clientHeight={height} onscrollcapture={scroll} role="log" aria-label={$t('bots.messages')}
    class="no-scrollbar min-h-0 min-w-0 flex-1 overflow-auto px-3 [overflow-anchor:none] md:px-6">
    <div aria-hidden="true" class={mobile ? 'h-[var(--mobile-header-h,60px)]' : 'h-12'} bind:clientHeight={topInset}></div>
    {#if detail.query.error}<ErrorToast message={detail.query.error} retry={() => detail.query.refetch()} />{/if}
    {#if topic && rows.length === 0}
      <p class="py-8 text-center text-sm text-muted-foreground">{$t('botTopics.emptyDetail')}</p>
    {:else if topic}
      <div class="relative w-full" style:height={`${totalSize}px`}>
        {#if detail.query.hasNextPage}
          <div class="absolute top-4 left-0" bind:clientHeight={headerHeight}>
            <Button variant="ghost" size="sm" disabled={detail.query.isFetchingNextPage} onclick={loadOlder}>
              {$t('common.loadMore')}
            </Button>
          </div>
        {/if}
        {#each items as item (item.key)}
          {@const current = rows[item.index]}
          <div class="absolute left-0 w-full" style:top={`${item.start - topInset}px`} data-index={item.index} use:measure>
            {#if current.kind === 'message'}
              <div class="group/entry" data-bot-entry-id={current.entry.id} data-highlighted={marked === current.entry.id ? '' : undefined}>
                {@render row(current.entry)}
              </div>
            {:else if current.kind === 'notice'}
              {@render noticeRow(current.notices)}
            {:else if current.kind === 'trigger_group'}
              <BotTriggerEvent events={current.group.events} {mobile} />
            {:else if current.kind === 'workflow'}
              {@render workflowRow(current.entry)}
            {:else if current.kind === 'peer_exchange'}
              <BotPeerExchange exchange={current.exchange} {bots} botId={chat.botId} topicId={chat.view.topic} {mobile} />
            {:else if current.kind === 'contextEnd'}
              <div role="separator" aria-label={$t('botTopics.contextAbove')} class="flex items-center gap-3 text-xs text-muted-foreground before:h-px before:flex-1 before:bg-border/70 after:h-px after:flex-1 after:bg-border/70">
                {$t('botTopics.contextAbove')}
              </div>
            {:else if current.kind === 'heading'}
              <h3 class="text-center text-xs font-normal text-muted-foreground">
                {$t('botTopics.replies', { n: topic.reply_count })}
                {#if replies[0]} · {new Date(replies[0].created_at).toLocaleDateString($currentLocale, { month: 'long', day: 'numeric' })}{/if}
              </h3>
            {:else if current.kind === 'date'}
              <p class="text-center text-xs text-muted-foreground">
                {current.date.toLocaleDateString($currentLocale, { month: 'long', day: 'numeric' })}
              </p>
            {/if}
          </div>
        {/each}
      </div>
    {:else if !detail.query.error}
      <div role="status" aria-label={$t('chat.loadingConversation')} class="flex flex-col gap-3.5 py-4">
        <Skeleton class="h-12 w-2/5 self-end rounded-panel"/>
        <Skeleton class="h-3 w-20 self-center"/>
        <Skeleton class="h-20 w-3/4 rounded-panel"/>
        <Skeleton class="h-12 w-1/3 self-end rounded-panel"/>
      </div>
    {/if}
  </div>
  <ScrollToBottomButton show={!pinned || detail.focused} onclick={followSend} class="absolute inset-x-0 bottom-2 z-10 px-1 [.mobile-bot-chat_&]:bottom-[calc(var(--mobile-footer-h)+var(--mobile-scroll-button-gap))]" />
</div>
