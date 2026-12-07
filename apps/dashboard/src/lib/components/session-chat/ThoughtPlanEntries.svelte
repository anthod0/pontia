<script lang="ts">
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import CircleIcon from 'phosphor-svelte/lib/CircleIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import type { ManagedPlanEntry } from '../../../api/types'

  let { entries }: { entries: ManagedPlanEntry[] } = $props()
</script>

{#if entries.length}
  <ul class="mt-1 space-y-1 text-muted-foreground">
    {#each entries as entry, index (`${entry.content}:${index}`)}
      <li class="flex min-w-0 gap-2" aria-label={`${entry.content}: ${entry.status}`}>
        {#if entry.status === 'completed'}
          <CheckIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
        {:else if entry.status === 'in_progress'}
          <SpinnerGapIcon class="mt-0.5 size-4 shrink-0 animate-spin" aria-hidden="true" />
        {:else}
          <CircleIcon class="mt-1 size-3 shrink-0" aria-hidden="true" />
        {/if}
        <span class="min-w-0 break-words">{entry.content}</span>
      </li>
    {/each}
  </ul>
{/if}
