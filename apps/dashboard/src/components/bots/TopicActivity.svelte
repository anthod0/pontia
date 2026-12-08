<script lang="ts">
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import { t } from '$lib/i18n'
  import { botWorkStatusLabel } from '$lib/i18n/status'
  import type { BotTopicSummary } from '../../api/types'
  let {topic, label = false}: {topic: BotTopicSummary; label?: boolean} = $props()
</script>

{#if topic.status === 'open'}
  {#if topic.no_reply_message_id}
    <span class="inline-flex shrink-0 items-center gap-1 text-warning">
      <WarningCircleIcon class="size-3.5"/><span class={label ? undefined : 'sr-only'}>{$t('botTopics.noReplyShort')}</span>
    </span>
  {:else if topic.work_status.kind !== 'idle'}
    <span title={botWorkStatusLabel(topic.work_status, $t)} class="inline-flex shrink-0 items-center gap-1">
      <span class="size-[7px] rounded-full bg-current"></span><span class={label ? undefined : 'sr-only'}>{botWorkStatusLabel(topic.work_status, $t)}</span>
    </span>
  {/if}
{/if}
