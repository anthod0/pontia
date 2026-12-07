<script lang="ts">
  import { page } from '$app/state'
  import { Button } from '$lib/components/ui/button'
  import { cn } from '$lib/utils'
  import { t } from '$lib/i18n'
  import { createQuery, skipToken } from '@tanstack/svelte-query'
  import { useDeviceRuntime } from '../../device/context'
  import { botTopicView, openBotView } from '../../features/bots/topicRoute'
  import type { BotSummary } from '../../api/types'
  let { botId, class: className }: { botId: string; class?: string } = $props()
  const device = useDeviceRuntime()
  const summary = createQuery<BotSummary>(
    () => ({ queryKey: ['bot-summary', botId], queryFn: skipToken, enabled: false }),
    () => device.queryClient,
  )
  const stream = $derived(botTopicView(page.url.searchParams).mode === 'stream')
</script>

<div role="group" aria-label={$t('botTopics.topics')} class={cn('flex shrink-0 items-center rounded-chip bg-muted p-0.5', className)}>
  {#each ['stream', 'topics'] as const as view}
    {@const active = (view === 'stream') === stream}
    <Button
      size="xs"
      variant="ghost"
      aria-pressed={active}
      class={['rounded-chip px-3', active && 'bg-popover shadow-sm']}
      onclick={() => openBotView(botId, view === 'topics' ? { view: 'topics' } : {})}
    >
      {$t(view === 'stream' ? 'botTopics.stream' : 'botTopics.topics')}
      {#if view === 'topics' && summary.data?.todo_topic_count}<span class="size-1.5 rounded-full bg-primary"></span>{/if}
    </Button>
  {/each}
</div>
