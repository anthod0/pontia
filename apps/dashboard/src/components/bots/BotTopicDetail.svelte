<script lang="ts">
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { tick, untrack, type Snippet } from 'svelte'
  import { t, currentLocale } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import { entryText, withoutLinks } from '$lib/botQuote'
  import BotAvatar from './BotAvatar.svelte'
  import CircleHalfIcon from 'phosphor-svelte/lib/CircleHalfIcon'
  import { botWorkStatusLabel } from '$lib/i18n/status'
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
    root = $bindable(),
  }: {
    chat: BotChatController
    row: Snippet<[BotMessage]>
    ontodos: () => void
    mobile: boolean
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
  let pinned = true
  let lastReply: string | undefined
  $effect(() => {
    const latest = replies.at(-1)?.id
    if (latest && latest !== lastReply && pinned && !chat.view.message) {
      void tick().then(() => {
        if (root) root.scrollTop = root.scrollHeight
      })
    }
    lastReply = latest
  })
  let marked = $state<string | null>(null)
  let located: string | null = null
  $effect(() => {
    const id = chat.view.message
    if (!id) {
      located = null
      return
    }
    if (!root || !detail.root || detail.query.isFetching || detail.query.error || id === located) return
    if (id !== detail.root.id && !detail.entries.some((entry) => entry.id === id)) {
      untrack(() => detail.locate(id))
      return
    }
    located = id
    marked = id
    void tick().then(() => {
      if (!root?.isConnected || page.url.searchParams.get('message') !== id) return
      root.querySelector<HTMLElement>(`[data-bot-entry-id="${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'center' })
      const url = new URL(page.url)
      url.searchParams.delete('message')
      void goto(url, { replaceState: true, keepFocus: true, noScroll: true, state: page.state })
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
<div
  bind:this={root}
  onscroll={() => {
    if (root) pinned = root.scrollHeight - root.clientHeight - root.scrollTop < 64
  }}
  class="min-h-0 min-w-0 flex-1 space-y-3.5 overflow-auto px-3 py-4 md:px-6"
  style:padding-bottom={mobile ? `${bottomInset + 16}px` : undefined}
>
  {#if detail.query.error}<p role="alert">
      {detail.query.error.message}
      <Button variant="ghost" onclick={() => detail.query.refetch()}>{$t('common.retry')}</Button>
    </p>{/if}
  {#if topic && detail.root}
    {#if detail.query.hasNextPage}<Button
        variant="ghost"
        size="sm"
        disabled={detail.query.isFetchingNextPage}
        onclick={() => detail.query.fetchNextPage()}
      >
        {$t('common.loadMore')}
      </Button>{/if}
    {#each earlierContext as entry (entry.id)}{@render reference(entry, $t('botTopics.imported'))}{/each}
    {@render reference(detail.root, $t('botTopics.root'))}
    {#each laterContext as entry (entry.id)}{@render reference(entry, $t('botTopics.imported'))}{/each}
    <h3 class="flex items-center gap-2 text-xs text-muted-foreground">
      {$t('botTopics.replies', { n: topic.reply_count })}
      <span class="h-px flex-1 bg-border"></span>
      {#if replies[0]}{new Date(replies[0].created_at).toLocaleDateString($currentLocale, { month: 'long', day: 'numeric' })}{/if}
    </h3>
    {#each replies as entry, i (entry.id)}
      {#if i > 0 && new Date(entry.created_at).toDateString() !== new Date(replies[i - 1].created_at).toDateString()}
        <p class="text-center text-xs text-muted-foreground">
          {new Date(entry.created_at).toLocaleDateString($currentLocale, { month: 'long', day: 'numeric' })}
        </p>
      {/if}
      {@render message(entry)}
    {/each}
    {#if !detail.focused && topic.status === 'open' && topic.work_status.kind !== 'idle'}
      <p class="flex items-center gap-2 text-sm text-muted-foreground" role="status">
        <CircleHalfIcon weight="fill" class="size-3.5 shrink-0" />
        <span class="shimmer">{chat.timeline.bot?.name} {botWorkStatusLabel(topic.work_status, $t)}</span>
      </p>
    {/if}
    {#if detail.focused}
      <Button variant="ghost" size="sm" onclick={() => { pinned = true; detail.showLatest() }}>
        {$t('chat.scrollBottom')}
      </Button>
    {/if}
    <BotTopicNoReply {chat} {topic} />
  {:else if !detail.query.error}<p role="status">{$t('common.loading')}</p>{/if}
</div>
{#snippet reference(entry: BotMessage, label: string)}
  <details class="group/entry rounded-item border border-border/60 bg-muted/50" data-bot-entry-id={entry.id} data-highlighted={marked === entry.id ? '' : undefined}>
    <summary class="flex cursor-pointer list-none items-center gap-x-2 rounded-item px-3 py-2 text-sm hover:bg-muted group-data-highlighted/entry:ring-2 group-data-highlighted/entry:ring-primary/50">
      <span class="shrink-0 text-xs text-muted-foreground">{label}</span>
      <span class="min-w-0 flex-1 truncate">{withoutLinks(entry, entryText(entry))}</span>
      <span class="shrink-0 text-xs text-muted-foreground"> <MessageTime value={entry.created_at} class="px-0" /></span>
    </summary>
    <div class="p-3">{@render row(entry)}</div>
  </details>
{/snippet}
{#snippet message(entry: BotMessage)}
  <div class="group/entry flex gap-2" data-bot-entry-id={entry.id} data-highlighted={marked === entry.id ? '' : undefined}>
    {#if entry.kind === 'bot_reply' && chat.timeline.bot}
      <BotAvatar shape={chat.timeline.bot.avatar_shape} color={chat.timeline.bot.avatar_color} class="mt-1 size-6 shrink-0" />
    {/if}
    <div class="min-w-0 flex-1">{@render row(entry)}</div>
  </div>
{/snippet}
