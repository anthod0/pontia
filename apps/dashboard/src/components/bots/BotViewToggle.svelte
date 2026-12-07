<script lang="ts">
  import { page } from '$app/state'
  import { Button } from '$lib/components/ui/button'
  import { cn } from '$lib/utils'
  import { t } from '$lib/i18n'
  import { botTopicView, openBotView } from '../../features/bots/topicRoute'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  let { botId, filtered = false, class: className }: { botId: string; filtered?: boolean; class?: string } = $props()
  const stream = $derived(botTopicView(page.url.searchParams).mode === 'stream')
</script>

<div
  role="group"
  aria-label={$t('botTopics.topics')}
  class={cn('flex shrink-0 items-center rounded-chip bg-muted p-0.5', className)}
>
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
      {#if filtered && view === 'stream'}<EyeSlashIcon />{/if}
    </Button>
  {/each}
</div>
