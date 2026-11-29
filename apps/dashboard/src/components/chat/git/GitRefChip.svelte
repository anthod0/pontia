<script lang="ts">
  import { Badge } from '$lib/components/ui/badge'
  import TagIcon from 'phosphor-svelte/lib/TagIcon'
  import { t } from '$lib/i18n'
  import type { GitCommitRef } from '../../../api/types'
  import { groupRefs } from './gitHistory'
  import { laneColor } from './gitGraph'

  let { refs, color, compact = false }: { refs: GitCommitRef[], color: number, compact?: boolean } = $props()
  const groups = $derived(groupRefs(refs))
  const labels = $derived(groups.map(({ ref, remotes }) =>
    [$t(`git.ref.${ref.kind}`, { name: ref.name }), ...remotes].join(' ⇄ ')))
</script>

{#if groups.length}
  <span class={['inline-flex min-w-0 items-center gap-1', compact ? 'max-w-[45%] shrink-0' : 'flex-wrap']} title={labels.join('\n')}>
    {#each (compact ? groups.slice(0, 1) : groups) as { ref, remotes }, index}
      <Badge variant="outline" class={['h-4 min-w-0 max-w-[140px] shrink rounded-chip px-1.5 py-0 font-mono text-10 font-normal', ref.kind === 'head' && 'border-0 bg-selected text-primary', ref.kind === 'tag' && 'border-dashed', ref.kind === 'remote' && 'text-muted-foreground']} title={compact ? labels.join('\n') : labels[index]}>
        {#if ref.kind === 'tag'}<TagIcon class="size-2.5 shrink-0" />{:else if ref.kind !== 'head'}<i class="size-1.5 shrink-0 rounded-full" style:background={laneColor(color)}></i>{/if}
        <span class="truncate">{compact ? ref.name : [ref.name, ...remotes].join(' ⇄ ')}</span>
      </Badge>
    {/each}
    {#if compact && groups.length > 1}<Badge variant="outline" class="h-4 rounded-chip px-1 py-0 font-mono text-10 font-normal text-muted-foreground">+{groups.length - 1}</Badge>{/if}
  </span>
{/if}
