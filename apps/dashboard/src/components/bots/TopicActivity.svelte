<script lang="ts">
  import { topicDotClass } from './topicDot'
  import { t } from '$lib/i18n'
  import { botWorkStatusLabel } from '$lib/i18n/status'
  import type { BotTopicSummary } from '../../api/types'
  let {topic, label = false}: {topic: BotTopicSummary; label?: boolean} = $props()
</script>

{#if topic.status === 'open' && topic.work_status.kind !== 'idle'}
  <span title={botWorkStatusLabel(topic.work_status, $t)} class={['inline-flex items-center gap-1', label ? 'min-w-0' : 'shrink-0']}>
    <span class="{topicDotClass} bg-current"></span>
    <span class={label ? 'truncate' : 'sr-only'}>{botWorkStatusLabel(topic.work_status, $t)}</span>
  </span>
{/if}
