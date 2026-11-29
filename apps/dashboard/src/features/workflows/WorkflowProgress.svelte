<script lang="ts">
  import type { WorkflowNodeStatus } from '../../api/types'

  let { statuses, label }: { statuses: WorkflowNodeStatus[]; label: string } = $props()

  function segmentClass(status: WorkflowNodeStatus): string {
    switch (status) {
      case 'completed': return 'bg-success'
      case 'running': return 'bg-busy'
      case 'starting': return 'bg-busy [background-image:repeating-linear-gradient(-45deg,transparent_0_3px,color-mix(in_srgb,var(--color-surface)_55%,transparent)_3px_6px)]'
      case 'waiting_for_interaction':
      case 'blocked': return 'bg-interrupted'
      case 'failed': return 'bg-destructive'
      case 'cancelled':
      case 'paused': return 'bg-inactive/55'
      default: return 'bg-muted-foreground/20'
    }
  }
</script>

<div class="flex h-1 gap-0.5" role="img" aria-label={label}>
  {#each statuses as status}<span class={['min-w-0 flex-1', segmentClass(status)]} style="border-radius:1px"></span>{/each}
</div>
