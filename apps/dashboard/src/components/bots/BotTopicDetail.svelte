<script lang="ts">
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { tick, untrack, type Snippet } from 'svelte'
  import { get } from 'svelte/store'
  import { createVirtualizer } from '@tanstack/svelte-virtual'
  import { t, currentLocale } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import ScrollToBottomButton from '../chat/ScrollToBottomButton.svelte'
  import BotAvatar from './BotAvatar.svelte'
  import BotTopicNoReply from './BotTopicNoReply.svelte'
  import BotTopicActions from './BotTopicActions.svelte'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import type { BotMessage } from '../../api/types'
  import { openBotView } from '../../features/bots/topicRoute'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import SlidersHorizontalIcon from 'phosphor-svelte/lib/SlidersHorizontalIcon'
  let {
    chat,
    row,
    ontodos,
    mobile,
    bottomInset,
    navigation,
    root = $bindable(),
  }: {
    chat: BotChatController
    row: Snippet<[BotMessage]>
    ontodos: () => void
    mobile: boolean
    navigation?: Snippet
    bottomInset: number
    root?: HTMLElement
  } = $props()
  const detail = $derived(chat.detail)
  const topic = $derived(detail.topic)
  const context = $derived(detail.entries.filter((entry) => entry.membership === 'context'))
  const earlierContext = $derived(
    context.filter(
      (entry) =>
        detail.root &&
        (entry.created_at < detail.root.created_at ||
          (entry.created_at === detail.root.created_at && entry.id < detail.root.id)),
    ),
  )
  const laterContext = $derived(context.slice(earlierContext.length))
  const replies = $derived(detail.entries.filter((entry) => entry.membership === 'reply'))
  type TopicRow =
    | { kind: 'message'; key: string; entry: BotMessage }
    | { kind: 'date'; key: string; date: Date }
    | { kind: 'contextEnd' | 'heading' | 'noReply'; key: string }

  const rows = $derived.by(() => {
    const result: TopicRow[] = []
    if (!topic) return result
    if (detail.root) {
      for (const entry of [...earlierContext, detail.root, ...laterContext]) {
        result.push({ kind: 'message', key: entry.id, entry })
      }
      result.push({ kind: 'contextEnd', key: 'contextEnd' }, { kind: 'heading', key: 'heading' })
    }
    for (const [index, entry] of replies.entries()) {
      const date = new Date(entry.created_at)
      if (index && date.toDateString() !== new Date(replies[index - 1].created_at).toDateString()) {
        result.push({ kind: 'date', key: 'date-' + date.toDateString(), date })
      }
      result.push({ kind: 'message', key: entry.id, entry })
    }
    if (topic.status === 'open' && topic.no_reply_message_id) result.push({ kind: 'noReply', key: 'noReply' })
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
    const index = rows.findIndex(item => item.key === id)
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

{#if !mobile}
  <header class="min-w-0 px-6 pt-3">
    <nav class="flex items-center gap-1.5 text-xs text-muted-foreground" aria-label={$t('botTopics.topics')}>
      <button class="shrink-0 hover:underline" onclick={() => openBotView(chat.botId, { view: 'topics' })}>{$t('botTopics.topics')}</button>
      {#if topic}<CaretRightIcon class="size-3 shrink-0" /><span aria-current="page" class="truncate font-medium text-heading">{topic.title}</span>{/if}
    </nav>
    <div class="mt-2.5 flex items-center justify-between gap-4">
      {#if topic}
        <h1 class="min-w-0 break-words text-2xl font-semibold tracking-tight text-heading">
          <span class="text-muted-foreground">#</span> {topic.title}
          {#if topic.pinned}<PushPinIcon class="inline size-3.5 align-middle text-muted-foreground" aria-label={$t('botTopics.pinned')} />{/if}
          {#if topic.status === 'archived'}<span class="rounded-chip bg-muted px-2 py-1 align-middle text-xs font-medium">{$t('botTopics.archived')}</span>{/if}
        </h1>
        <BotTopicActions {chat} {topic} {ontodos} />
      {:else}
        <Button class="ml-auto bg-muted" variant="outline" size="icon" disabled aria-label={$t('botTopics.actions')}><SlidersHorizontalIcon /></Button>
      {/if}
    </div>
  </header>
{/if}
<div class="relative flex min-h-0 flex-1 flex-col">
  <div bind:this={root} bind:clientHeight={height} onscrollcapture={scroll} role="log" aria-label={$t('bots.messages')}
    class="no-scrollbar min-h-0 min-w-0 flex-1 overflow-auto px-3 [overflow-anchor:none] md:px-6">
    {#if navigation}
      <div class="mobile-bot-navigation -mx-3" bind:clientHeight={topInset}>{@render navigation()}</div>
    {/if}
    {#if detail.query.error}<p role="alert">
        {detail.query.error.message}
        <Button variant="ghost" onclick={() => detail.query.refetch()}>{$t('common.retry')}</Button>
      </p>{/if}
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
          <div class="absolute top-0 left-0 w-full" style:transform={`translateY(${item.start - topInset}px)`} data-index={item.index} use:measure>
            {#if current.kind === 'message'}
              {@render message(current.entry)}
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
            {:else if current.kind === 'noReply'}
              <BotTopicNoReply {chat} {topic} />
            {/if}
          </div>
        {/each}
      </div>
    {:else if !detail.query.error}<p role="status">{$t('common.loading')}</p>{/if}
  </div>
  <ScrollToBottomButton show={!pinned || detail.focused} onclick={followSend} class="absolute inset-x-0 bottom-2 z-10 px-1 [.mobile-bot-chat_&]:bottom-[calc(var(--mobile-footer-h)+var(--mobile-scroll-button-gap))]" />
</div>
{#snippet message(entry: BotMessage)}
  <div class="group/entry flex gap-2" data-bot-entry-id={entry.id} data-highlighted={marked === entry.id ? '' : undefined}>
    {#if entry.kind === 'bot_reply' && chat.timeline.bot}
      <BotAvatar shape={chat.timeline.bot.avatar_shape} color={chat.timeline.bot.avatar_color} class="mt-1 size-6 shrink-0" />
    {/if}
    <div class="min-w-0 flex-1">{@render row(entry)}</div>
  </div>
{/snippet}
