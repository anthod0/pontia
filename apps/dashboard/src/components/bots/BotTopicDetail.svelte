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
  import BotTopicStatus from './BotTopicStatus.svelte'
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
  <header class="col-start-1 row-start-2 min-w-0 px-8 pt-3">
    <nav class="flex items-center gap-1.5 text-xs text-muted-foreground" aria-label={$t('botTopics.topics')}>
      <button class="shrink-0 hover:underline" onclick={() => openBotView(chat.botId, { view: 'topics' })}>{$t('botTopics.topics')}</button>
      {#if topic}<CaretRightIcon class="size-3 shrink-0" /><span aria-current="page" class="truncate font-medium text-heading">{topic.title}</span>{/if}
    </nav>
    {#if topic}<h2 class="mt-3 break-words text-2xl font-semibold tracking-tight text-heading">
      <span class="text-muted-foreground">#</span> {topic.title}
    </h2>{/if}
  </header>
{/if}
{#if topic}
  {#if mobile}
    <div class="flex flex-wrap items-center gap-2 border-b px-4 py-2 text-xs text-muted-foreground">
      <BotTopicStatus {topic} /> · {$t('botTopics.messages', { n: topic.message_count })} ·
      <button class="hover:underline" onclick={ontodos}>{$t('botTopics.todos', { n: topic.open_todo_count })}</button>
      · <MessageTime value={topic.archived_at ?? topic.last_activity_at} />
    </div>
  {:else}
    <aside class="col-start-2 row-start-2 row-end-5 min-h-0 overflow-auto border-l bg-card px-[18px] py-[18px] text-sm" aria-label={$t('botTopics.properties')}>
      <h3 class="mb-4 text-xs font-semibold text-muted-foreground">{$t('botTopics.properties')}</h3>
      <dl class="grid auto-rows-8 grid-cols-[70px_1fr] items-center text-xs">
        <dt class="text-muted-foreground">{$t('common.status')}</dt><dd><BotTopicStatus {topic} /></dd>
        <dt class="text-muted-foreground">{$t('botTopics.todoShort')}</dt><dd><button class="hover:underline" onclick={ontodos}>{$t('botTopics.todos', { n: topic.open_todo_count })}</button></dd>
        <dt class="text-muted-foreground">{$t('botTopics.messageCount')}</dt><dd>{$t('botTopics.messages', { n: topic.message_count })}</dd>
        <dt class="text-muted-foreground">{$t(topic.archived_at ? 'botTopics.archivedAt' : 'common.updated')}</dt><dd><MessageTime value={topic.archived_at ?? topic.last_activity_at} /></dd>
        <dt class="text-muted-foreground">{$t('botTopics.createdAt')}</dt><dd><MessageTime value={topic.created_at} /></dd>
      </dl>
      <div class="mt-3.5 border-t pt-3.5">
        <h3 class="mb-2 text-xs font-semibold text-muted-foreground">{$t('botTopics.actions')}</h3>
        <BotTopicActions {chat} {topic} detail />
      </div>
    </aside>
  {/if}
{/if}
<div
  bind:this={root}
  onscroll={() => {
    if (root) pinned = root.scrollHeight - root.clientHeight - root.scrollTop < 64
  }}
  class="col-start-1 row-start-3 min-h-0 min-w-0 flex-1 space-y-3.5 overflow-auto px-3 py-4 md:max-w-[760px] md:px-8"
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
    <summary class="flex cursor-pointer list-none items-baseline gap-x-3 rounded-item px-3.5 py-2.5 text-sm hover:bg-muted group-data-highlighted/entry:ring-2 group-data-highlighted/entry:ring-primary/50">
      <span class="shrink-0 text-xs text-muted-foreground">{label}</span>
      <span class="line-clamp-2 min-w-0 flex-1 [overflow-wrap:anywhere]">{withoutLinks(entry, entryText(entry))}</span>
      <span class="text-right text-xs text-muted-foreground">{entry.kind === 'user_input' ? $t('bots.you') : chat.timeline.bot?.name} · <MessageTime value={entry.created_at} class="px-0" /></span>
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
