<script lang="ts">
  import { topicDotClass } from './topicDot'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import { t } from '$lib/i18n'
  import { botWorkStatusLabel } from '$lib/i18n/status'
  import type { BotTopicSummary } from '../../api/types'

  let { topic }: { topic: BotTopicSummary } = $props()
  const archived = $derived(topic.status === 'archived')
  const running = $derived(!archived && topic.work_status.kind !== 'idle')
</script>

<span class="inline-flex shrink-0 items-center gap-1.5">
  {#if archived}
    <ArchiveIcon class="size-3.5" />
  {:else}
    <span class={[topicDotClass, running ? 'bg-heading motion-safe:animate-pulse' : 'border border-muted-foreground']}></span>
  {/if}
  <span class="sr-only">
    {archived ? $t('botTopics.archived') : topic.work_status.kind === 'idle' ? $t('state.idle') : botWorkStatusLabel(topic.work_status, $t)}
  </span>
</span>
