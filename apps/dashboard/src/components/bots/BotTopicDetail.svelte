<script lang="ts">
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { tick, untrack, type Snippet } from 'svelte'
  import { t, currentLocale } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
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
  <header class="col-start-1 row-start-2 min-w-0 border-b px-5 py-3">
    <Button variant="ghost" size="xs" onclick={() => openBotView(chat.botId, { view: 'topics' })}>
      <CaretLeftIcon />{$t('botTopics.topics')}
    </Button>
    {#if topic}<h2 class="mt-2 break-words text-xl font-semibold text-heading">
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
    <aside class="col-start-2 row-start-2 row-end-5 min-h-0 overflow-auto border-l px-4 py-5 text-sm" aria-label={$t('botTopics.properties')}>
      <h3 class="mb-4 text-xs font-semibold text-muted-foreground">{$t('botTopics.properties')}</h3>
      <dl class="grid grid-cols-[auto_1fr] items-baseline gap-x-3 gap-y-3 text-xs">
        <dt class="text-muted-foreground">{$t('common.status')}</dt><dd><BotTopicStatus {topic} /></dd>
        <dt class="text-muted-foreground">{$t('botTopics.todoShort')}</dt><dd><button class="hover:underline" onclick={ontodos}>{$t('botTopics.todos', { n: topic.open_todo_count })}</button></dd>
        <dt class="text-muted-foreground">{$t('botTopics.messageCount')}</dt><dd>{$t('botTopics.messages', { n: topic.message_count })}</dd>
        <dt class="text-muted-foreground">{$t(topic.archived_at ? 'botTopics.archivedAt' : 'common.updated')}</dt><dd><MessageTime value={topic.archived_at ?? topic.last_activity_at} /></dd>
        <dt class="text-muted-foreground">{$t('botTopics.createdAt')}</dt><dd><MessageTime value={topic.created_at} /></dd>
      </dl>
      <div class="mt-5 border-t pt-4">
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
  class="col-start-1 row-start-3 min-h-0 min-w-0 flex-1 space-y-4 overflow-auto px-3 py-4 md:px-5"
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
    {@render imported(earlierContext)}
    <section class="space-y-2 border-l-2 pl-3">
      <h3 class="text-xs font-medium text-muted-foreground">{$t('botTopics.root')}</h3>
      {@render message(detail.root)}
    </section>
    {@render imported(laterContext)}
    <h3 class="flex items-center gap-2 text-xs text-muted-foreground after:h-px after:flex-1 after:bg-border">
      {$t('botTopics.replies', { n: topic.reply_count })}
    </h3>
    {#each replies as entry, i (entry.id)}
      {#if !i || new Date(entry.created_at).toDateString() !== new Date(replies[i - 1].created_at).toDateString()}
        <p class="text-center text-xs text-muted-foreground">
          {new Date(entry.created_at).toLocaleDateString($currentLocale, { month: 'long', day: 'numeric' })}
        </p>
      {/if}
      {@render message(entry)}
    {/each}
    {#if detail.focused}
      <Button variant="ghost" size="sm" onclick={() => { pinned = true; detail.showLatest() }}>
        {$t('chat.scrollBottom')}
      </Button>
    {/if}
    <BotTopicNoReply {chat} {topic} />
  {:else if !detail.query.error}<p role="status">{$t('common.loading')}</p>{/if}
</div>
{#snippet imported(entries: BotMessage[])}
  {#if entries.length}<h3 class="text-xs text-muted-foreground">{$t('botTopics.imported')}</h3>{/if}
  {#each entries as entry (entry.id)}{@render message(entry)}{/each}
{/snippet}
{#snippet message(entry: BotMessage)}
  <div class="group/entry" data-bot-entry-id={entry.id} data-highlighted={marked === entry.id ? '' : undefined}>
    {@render row(entry)}
  </div>
{/snippet}
