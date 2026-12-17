<script lang="ts">
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import Hand from 'phosphor-svelte/lib/HandPalmIcon'
  import { t } from '$lib/i18n'
  import type { WorkflowListItemView } from '../../api/types'
  import { elapsedLabel, workflowTone, workflowTimeAgo } from '../workflows/model'
  import WorkflowStatusIcon from '../workflows/WorkflowStatusIcon.svelte'
  import WorkflowProgress from '../workflows/WorkflowProgress.svelte'
  let {
    item,
    finished,
    open,
    now,
  }: { item: WorkflowListItemView; finished: boolean; open: (id: string) => void; now: number } = $props()
  const tone = $derived(workflowTone(item.state))
  const blocked = $derived(item.node_statuses.find((n) => n.status === 'blocked' || n.status === 'waiting_for_interaction'))
</script>

<button
  class="automation-row"
  onclick={() => open(item.workflow_id)}
  aria-label={$t('automation.open', { name: item.title })}
>
  <span class={['mt-0.5 grid size-4 place-items-center', tone]}>
    <WorkflowStatusIcon status={item.state} class={item.state === 'running' ? 'motion-safe:animate-pulse' : 'size-4'} />
  </span>
  <span class="min-w-0">
    <span class="block truncate font-medium text-heading" title={item.title}>{item.title}</span>
    <span class="automation-meta flex items-center gap-1.5 overflow-hidden whitespace-nowrap">
      <span class={tone}>{$t(`workflows.state.${item.state}`)}</span> · {item.agent_completed_count}/{item.agent_total_count}
      {#if finished}
        · {workflowTimeAgo(item.updated_at, $t, now)}
      {:else}
        <span class="shrink-0 [&_span]:size-1.5 [&_span]:flex-none [&_span]:rounded-full">
          <WorkflowProgress
            statuses={item.node_statuses.map((n) => n.status)}
            label={$t('workflows.progress', { completed: item.agent_completed_count, total: item.agent_total_count })}
          />
        </span>
        {#if item.current_phase_name}
          · <span class="truncate" title={item.current_phase_name}>{item.current_phase_name}</span>{/if}
        · {elapsedLabel(item.elapsed_ms)}
      {/if}
    </span>
    {#if item.state === 'blocked'}<span class="automation-meta block truncate text-interrupted">
        <Hand class="inline size-3.5" />
        {$t('automation.waiting', { node: blocked?.id ?? item.current_phase_name ?? item.title })}
      </span>
    {:else if item.failure_message}<span class="automation-meta block truncate text-destructive">
        {item.failure_message}
      </span>{/if}
  </span>
  <Caret class="size-4 self-center" />
</button>
