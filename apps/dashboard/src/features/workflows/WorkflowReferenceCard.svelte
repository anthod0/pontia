<script lang="ts">
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon'
  import { t } from '$lib/i18n'
  import type { BotWorkflowEntry, WorkflowListItemView } from '../../api/types'

  let { workflowId, title, entry, workflow, onopen }: {
    workflowId: string
    title: string
    entry?: BotWorkflowEntry
    workflow?: WorkflowListItemView
    onopen: (workflowId: string) => void
  } = $props()
  const state = $derived(workflow?.state ?? entry?.state)
  const summary = $derived(workflow ? workflow.failure?.summary ?? workflow.failure_message : entry?.failure?.summary)
  const currentTitle = $derived(workflow?.title ?? title)
</script>

<button
  type="button"
  data-workflow-reference={workflowId}
  class="flex w-full max-w-sm items-center gap-3 rounded-panel border border-border bg-background p-3 text-left outline-none transition-colors hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
  aria-label={$t('workflows.openReference', { title: currentTitle })}
  onclick={() => onopen(workflowId)}
>
  <span class="grid size-9 shrink-0 place-items-center rounded-item bg-primary/10 text-primary"><TreeStructureIcon class="size-5" /></span>
  <span class="min-w-0 flex-1">
    <span class="block text-xs font-medium text-muted-foreground">
      {state ? $t(`workflows.state.${state}` as 'workflows.state.running') : $t('workflows.reference')}
    </span>
    <span class="block truncate text-sm font-medium text-heading">{currentTitle}</span>
    {#if summary}<span class="block text-xs text-destructive">{summary}</span>{/if}
    {#if workflow}
      <span class="block text-11 text-muted-foreground tabular-nums">{workflow.agent_completed_count}/{workflow.agent_total_count} {$t('workflows.nodes')}</span>
    {:else}
      <code class="block truncate text-11 text-muted-foreground">{workflowId}</code>
    {/if}
  </span>
  <ArrowSquareOutIcon class="size-4 shrink-0 text-muted-foreground" />
</button>
