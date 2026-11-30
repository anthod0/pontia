<script lang="ts">
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import GraphIcon from 'phosphor-svelte/lib/GraphIcon'
  import { t } from '$lib/i18n'

  let { workflowId, title, onopen }: { workflowId: string; title: string; onopen: (workflowId: string) => void } = $props()
</script>

<button
  type="button"
  data-workflow-reference={workflowId}
  class="flex w-full max-w-sm items-center gap-3 rounded-panel border border-border bg-background p-3 text-left outline-none transition-colors hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
  aria-label={$t('workflows.openReference', { title })}
  onclick={() => onopen(workflowId)}
>
  <span class="grid size-9 shrink-0 place-items-center rounded-item bg-primary/10 text-primary"><GraphIcon class="size-5" /></span>
  <span class="min-w-0 flex-1">
    <span class="block text-xs font-medium text-muted-foreground">{$t('workflows.reference')}</span>
    <span class="block truncate text-sm font-medium text-heading">{title}</span>
    <code class="block truncate text-11 text-muted-foreground">{workflowId}</code>
  </span>
  <ArrowSquareOutIcon class="size-4 shrink-0 text-muted-foreground" />
</button>
