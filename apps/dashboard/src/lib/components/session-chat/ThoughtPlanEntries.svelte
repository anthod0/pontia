<script lang="ts">
  import ThoughtOutputBox from './ThoughtOutputBox.svelte'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import CircleIcon from 'phosphor-svelte/lib/CircleIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import type { ManagedPlanEntry } from '../../../api/types'

  let { entries }: { entries: ManagedPlanEntry[] } = $props()
</script>

{#if entries.length}
  <div class="mt-1 font-mono text-[11.5px] leading-relaxed sm:text-xs">
    <ThoughtOutputBox content={entries.map((entry) => entry.content).join('\n')} open>
      {#snippet action()}
        <span class="absolute right-2 top-2 text-muted-foreground">
          {entries.filter((entry) => entry.status === 'completed').length} / {entries.length}
        </span>
      {/snippet}
      <ul class="space-y-1 py-2 pl-3 pr-14 text-muted-foreground">
        {#each entries as entry, index (`${entry.content}:${index}`)}
          <li class="flex min-w-0 gap-2" aria-label={`${entry.content}: ${entry.status}`}>
            {#if entry.status === 'completed'}
              <CheckIcon class="mt-0.5 size-4 shrink-0 text-success" aria-hidden="true" />
            {:else if entry.status === 'in_progress'}
              <SpinnerGapIcon
                class="mt-0.5 size-4 shrink-0 motion-safe:animate-spin text-primary"
                aria-hidden="true"
              />
            {:else}
              <CircleIcon class="mt-1 size-3 shrink-0" aria-hidden="true" />
            {/if}
            <span
              class="min-w-0 break-words"
              class:line-through={entry.status === 'completed'}
              class:text-foreground={entry.status === 'in_progress'}
            >
              {entry.content}
            </span>
          </li>
        {/each}
      </ul>
    </ThoughtOutputBox>
  </div>
{/if}
