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
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import CrosshairIcon from 'phosphor-svelte/lib/CrosshairIcon'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import type { BotMessage } from '../../api/types'
  import { openBotView } from '../../features/bots/topicRoute'
  import { avatarColors } from './avatar'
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
    if (id !== detail.root.id && !detail.entries.some((entry) => entry.id === id) && detail.query.hasNextPage) {
      untrack(() => void detail.query.fetchNextPage())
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

<header class="shrink-0 space-y-2 border-b px-3 py-3">
  {#if !mobile}<div class="flex flex-wrap items-center gap-2">
      <Button variant="ghost" size="xs" onclick={() => openBotView(chat.botId, { view: 'topics' })}>
        <CaretLeftIcon />{$t('botTopics.topics')}
      </Button>
      {#if topic}
        <Button class="ml-auto" variant="ghost" size="xs" onclick={() => chat.jumpTo(topic!.root_message_id)}>
          <CrosshairIcon />{$t('botTopics.locate')}
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-pressed={topic.pinned}
          class="aria-pressed:bg-primary/10 aria-pressed:text-primary"
          aria-label={$t(topic.pinned ? 'botTopics.unpin' : 'botTopics.pin')}
          onclick={() => chat.updateTopic(topic!, { pinned: !topic!.pinned })}
        >
          <PushPinIcon />
        </Button>
        <BotTopicActions {chat} {topic} detail />
      {/if}
    </div>{/if}
  {#if topic}
    {#if !mobile}<h2 class="flex items-center gap-2 text-xl font-semibold">
        <span style:color={topic.status === 'archived' ? undefined : avatarColors[topic.color]}>#</span><button
          class="group flex items-center gap-2 hover:underline"
          onclick={() => chat.rename(topic!)}
        >
          {topic.title}<PencilSimpleIcon
            class="size-4 opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100"
          />
        </button>
        {#if topic.status === 'archived'}<small class="rounded-chip bg-muted px-2 text-xs text-muted-foreground">
            {$t('botTopics.archived')}
          </small>{/if}
      </h2>{/if}
    <p class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
      {$t('botTopics.messages', { n: topic.message_count })} ·
      <button class="hover:underline" onclick={ontodos}>{$t('botTopics.todos', { n: topic.open_todo_count })}</button>
      · {#if topic.archived_at}{$t('botTopics.archivedAt')}{/if}
      <MessageTime value={topic.archived_at ?? topic.last_activity_at} />
    </p>
  {/if}
</header>
<div
  bind:this={root}
  onscroll={() => {
    if (root) pinned = root.scrollHeight - root.clientHeight - root.scrollTop < 64
  }}
  class="min-h-0 flex-1 space-y-4 overflow-auto px-2 py-4"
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
    <section class="space-y-2 rounded-panel border bg-card p-3">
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
