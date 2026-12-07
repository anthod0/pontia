<script lang="ts">
  import type { BotTopicSummary } from '../../api/types'
  import { avatarColors } from './avatar'
  import { currentLocale, t } from '$lib/i18n'
  import { botWorkStatusLabel } from '$lib/i18n/status'
  import { formatRelativeTime } from '$lib/format'
  import { openBotView } from '../../features/bots/topicRoute'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  let {
    topic,
    botName,
    inline = false,
  }: { topic: BotTopicSummary; botName: string; inline?: boolean } = $props()
</script>

<button
  style:border-color={inline ? avatarColors[topic.color] : undefined}
  style:background-color={inline ? `color-mix(in srgb, ${avatarColors[topic.color]} 6%, var(--card))` : undefined}
  type="button"
  class={[
    'block max-w-full border bg-card text-left transition-colors hover:bg-muted/60 focus-visible:ring-2 focus-visible:ring-ring',
    topic.pinned && !inline && 'bg-muted/50',
    inline ? 'w-fit min-w-48 rounded-item px-3 py-2' : 'w-full rounded-panel p-4',
  ]}
  onclick={() => openBotView(topic.bot_id, { topic: topic.id })}
>
  <span class="flex items-center gap-2">
    <span style:color={topic.status === 'archived' ? undefined : avatarColors[topic.color]} class="font-mono font-bold">
      #
    </span>
    <strong class="min-w-0 flex-1 truncate text-sm text-heading">{topic.title}</strong>
    {#if topic.pinned}<PushPinIcon class="size-3.5 text-primary" />{/if}
    {#if topic.status === 'archived'}<small class="rounded-chip bg-muted px-2 text-muted-foreground">
        {$t('botTopics.archived')}
      </small>{/if}
    <time
      datetime={topic.archived_at ?? topic.last_activity_at}
      class={['shrink-0 text-xs text-muted-foreground', !inline && 'mr-6']}
    >
      {topic.archived_at ? $t('botTopics.archivedAt') : ''}
      {formatRelativeTime(topic.archived_at ?? topic.last_activity_at, $currentLocale)}
    </time>
  </span>
  <span class="my-1.5 line-clamp-2 text-sm text-muted-foreground">
    {#if topic.latest_reply}{topic.latest_reply.kind === 'user_input' ? $t('bots.you') : botName} · {topic.latest_reply
        .summary}{:else}{topic.root_summary}{/if}
  </span>
  <span class="flex items-center gap-2 text-xs text-muted-foreground">
    {$t(inline ? 'botTopics.replies' : 'botTopics.messages', { n: inline ? topic.reply_count : topic.message_count })}
    {#if topic.open_todo_count}<span class="rounded-chip bg-primary/10 px-2 py-0.5 text-primary">
        {$t('botTopics.todos', { n: topic.open_todo_count })}
      </span>{/if}
    {#if !inline && topic.status === 'open' && topic.work_status.kind !== 'idle'}
      <span role="status" class="shimmer text-primary">{botWorkStatusLabel(topic.work_status, $t)}</span>
    {/if}
    <CaretRightIcon class="ml-auto" />
  </span>
</button>
