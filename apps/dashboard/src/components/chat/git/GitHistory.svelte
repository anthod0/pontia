<script lang="ts">
  import { currentLocale, t } from '$lib/i18n'
  import { formatDateTime } from '$lib/format'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import GitGraphCell from './GitGraphCell.svelte'
  import { focusLanes, graphGeometry, type GraphRow } from './gitGraph'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import * as Alert from '$lib/components/ui/alert/index.js'
  import { Button } from '$lib/components/ui/button/index.js'
  import { Skeleton } from '$lib/components/ui/skeleton/index.js'
  import type { DeviceRuntime } from '../../../device/runtime'
  import type { GitCommitFile, GitCommitSummary } from '../../../api/types'
  import GitCommitDetail from './GitCommitDetail.svelte'
  import GitRefChip from './GitRefChip.svelte'
  import { commitTime } from './gitHistory'
  import { shortSha } from './gitChanges'

  let { device, workspaceId, ref, now, commitsQuery, historyRows, onparent, selected, inline, selectFirst = false, oncommit, onfile }: {
    device: DeviceRuntime
    workspaceId: string
    ref: string | null
    now: number
    commitsQuery: ReturnType<DeviceRuntime['workspaceQueries']['createWorkspaceGitCommitsQuery']>
    historyRows: { commit: GitCommitSummary, row: GraphRow }[]
    onparent: (sha: string) => void
    selected: string | null
    inline: boolean
    selectFirst?: boolean
    oncommit: (sha: string) => void
    onfile: (sha: string, file: GitCommitFile, files: GitCommitFile[]) => void
  } = $props()

  const geometry = $derived(graphGeometry(historyRows.reduce((max, { row }) => Math.max(max, row.width), 1), inline))
  const bySha = $derived(new Map(historyRows.map(({ commit, row }) => [commit.sha, row])))
  let hover = $state<string | null>(null)
  const focus = $derived(focusLanes(bySha.get(hover ?? selected ?? '')))
  let clipped = $state(false)
  function measureTitle(node: HTMLElement, active: boolean) {
    let observer: ResizeObserver | undefined
    function observe(selected: boolean) {
      observer?.disconnect()
      if (!selected) return
      const measure = () => { clipped = node.scrollWidth > node.clientWidth }
      measure()
      observer = new ResizeObserver(measure)
      observer.observe(node)
    }
    observe(active)
    return { update: observe, destroy: () => observer?.disconnect() }
  }

  $effect(() => {
    const first = historyRows[0]
    if (selectFirst && !selected && first) oncommit(first.commit.sha)
  })
</script>

{#if !ref}
  <p class="px-10 py-3 text-xs text-muted-foreground">{$t('git.noCommits')}</p>
{:else if commitsQuery.isError && !historyRows.length}
  <Alert.Root variant="destructive" class="m-3 w-auto"><WarningCircleIcon /><Alert.Title>{$t('git.historyFailed')}</Alert.Title><Alert.Description><span class="font-mono text-xs break-words text-foreground">{commitsQuery.error.message}</span><Button variant="outline" size="sm" class="mt-2" onclick={() => commitsQuery.refetch()}><ArrowClockwiseIcon data-icon="inline-start" />{$t('common.retry')}</Button></Alert.Description></Alert.Root>
{:else if !commitsQuery.data}
  <div role="status" aria-label={$t('common.loading')} class="px-4">{#each [70, 52, 64, 45, 58] as width}<div class="flex h-[30px] items-center"><Skeleton class="h-3.5" style="width: {width}%" /></div>{/each}</div>
{:else if !historyRows.length}
  <p class="px-10 py-3 text-xs text-muted-foreground">{$t('git.noCommits')}</p>
{:else}
  <div class="@container pb-2" style:--graph-w={geometry.width + 'px'}>
    <ul class="px-2" aria-label={$t('git.historyView')}>
      {#each historyRows as { commit, row } (commit.sha)}
        {@const active = selected === commit.sha}
        <li>
          <button type="button" data-git-row={commit.sha} onclick={() => oncommit(commit.sha)} onpointerenter={(event) => { if (event.pointerType !== 'touch') hover = commit.sha }} onpointerleave={() => { hover = null }}
            aria-expanded={inline ? active : undefined}
            class={['graph-row group relative grid w-full min-w-0 grid-cols-[var(--graph-w)_minmax(0,1fr)_auto] items-center gap-x-2 rounded-item px-2 text-left outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-primary/55 focus-visible:ring-inset h-[30px] max-lg:h-11', !inline && active && 'selected']}>
            <GitGraphCell {row} {geometry} {focus} unpushed={commit.pushed === false} />
            <span class="flex min-w-0 items-center gap-1.5">
              <span use:measureTitle={inline && active} class={['min-w-[4em] truncate text-13', active && 'font-medium text-heading']}>{commit.subject || $t('git.noSubject')}</span>
              <GitRefChip refs={commit.refs ?? []} color={row.color} compact />
            </span>
            <span class="flex shrink-0 items-center gap-2 text-right text-11 text-muted-foreground">
              <span class="hidden size-4 place-items-center rounded-full bg-muted text-10 @min-[400px]:grid @min-[560px]:hidden" title={commit.author_name}>{commit.author_name.slice(0, 1).toUpperCase()}</span>
              <span class="hidden w-[92px] truncate @min-[560px]:block" title={commit.author_name}>{commit.author_name}</span>
              <span class="hidden w-[7ch] font-mono group-hover:text-foreground @min-[400px]:block">{shortSha(commit.sha)}</span>
              <time class="w-[4.8em] whitespace-nowrap tabular-nums" datetime={commit.authored_at} title={formatDateTime(commit.authored_at, $currentLocale)}>{commitTime(new Date(commit.authored_at), new Date(now), $currentLocale, $t)}</time>
            </span>
          </button>
          {#if inline && active}
            <div class="grid grid-cols-[var(--graph-w)_minmax(0,1fr)] gap-x-2 pl-2">
              <GitGraphCell slots={row.after} {geometry} {focus} />
              <div class="pb-2"><GitCommitDetail {device} {workspaceId} sha={commit.sha} {row} refs={commit.refs} showTitle={clipped} inline onopen={(file, files) => onfile(commit.sha, file, files)} {onparent} /></div>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if commitsQuery.hasNextPage}
      <div class="mx-2 grid grid-cols-[var(--graph-w)_minmax(0,1fr)] items-center gap-x-2 px-2">
        <GitGraphCell slots={historyRows.at(-1)?.row.after} {geometry} {focus} fade />
        <div class="py-2 text-center"><Button variant="outline" size="sm" disabled={commitsQuery.isFetchingNextPage} onclick={() => commitsQuery.fetchNextPage()}>{$t('common.loadMore')}</Button></div>
      </div>
    {/if}
  </div>
{/if}

<style>
  .graph-row { --row-bg: var(--surface); }
  .graph-row:hover { --row-bg: var(--muted); }
  .graph-row.selected { --row-bg: var(--selected); background-color: var(--row-bg); }
</style>
