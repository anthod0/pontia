<script lang="ts">
  import { currentLocale, t } from '$lib/i18n'
  import { formatDateTime } from '$lib/format'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import GitGraphCell from './GitGraphCell.svelte'
  import { layoutGraph, focusLanes, graphGeometry, laneColor } from './gitGraph'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import * as Alert from '$lib/components/ui/alert/index.js'
  import { Button } from '$lib/components/ui/button/index.js'
  import { Skeleton } from '$lib/components/ui/skeleton/index.js'
  import type { DeviceRuntime } from '../../../device/runtime'
  import type { GitCommitFile } from '../../../api/types'
  import GitCommitDetail from './GitCommitDetail.svelte'
  import { shortSha } from './gitChanges'

  let { device, workspaceId, ref, upstream, selected, inline, selectFirst = false, oncommit, onfile }: {
    device: DeviceRuntime
    workspaceId: string
    ref: string | null
    upstream?: string | null
    selected: string | null
    inline: boolean
    selectFirst?: boolean
    oncommit: (sha: string) => void
    onfile: (sha: string, file: GitCommitFile, files: GitCommitFile[]) => void
  } = $props()

  // The panel recreates this view for each device and Workspace.
  // svelte-ignore state_referenced_locally
  const queries = device.workspaceQueries
  const commitsQuery = queries.createWorkspaceGitCommitsQuery(() => workspaceId, () => ref)
  const commits = $derived(commitsQuery.data?.pages.flatMap(page => page.commits) ?? [])
  const date = $derived(new Intl.DateTimeFormat($currentLocale, { dateStyle: 'medium' }))
  const time = $derived(new Intl.DateTimeFormat($currentLocale, { hour: '2-digit', minute: '2-digit' }))
  const firstPushed = $derived(commits.find(commit => commit.pushed !== false)?.sha)
  const rows = $derived(layoutGraph(commits))
  const geometry = $derived(graphGeometry(rows.reduce((max, row) => Math.max(max, row.width), 1), inline))
  const bySha = $derived(new Map(commits.map((commit, i) => [commit.sha, rows[i]])))
  let hover = $state<string | null>(null)
  const focus = $derived(focusLanes(bySha.get(hover ?? selected ?? '')))
  export function mergedLanes(sha: string) { return bySha.get(sha)?.merged ?? [] }

  const days = $derived.by(() => {
    const groups: { label: string; start: number; commits: typeof commits }[] = []
    const today = new Date()
    const yesterday = new Date(today)
    yesterday.setDate(today.getDate() - 1)
    const relativeDay = new Intl.RelativeTimeFormat($currentLocale, { numeric: 'auto' })
    for (const [index, commit] of commits.entries()) {
      const authored = new Date(commit.authored_at)
      const day = authored.toDateString()
      const label = day === today.toDateString() ? relativeDay.format(0, 'day') : day === yesterday.toDateString() ? relativeDay.format(-1, 'day') : date.format(authored)
      if (groups.at(-1)?.label !== label) groups.push({ label, start: index, commits: [] })
      groups.at(-1)!.commits.push(commit)
    }
    return groups
  })

  $effect(() => {
    if (selectFirst && !selected && commits[0]) oncommit(commits[0].sha)
  })

  export function refresh() { if (ref) return commitsQuery.refetch() }
</script>

{#if !ref}
  <p class="px-10 py-3 text-xs text-muted-foreground">{$t('git.noCommits')}</p>
{:else if commitsQuery.isError && !commits.length}
  <Alert.Root variant="destructive" class="m-3 w-auto"><WarningCircleIcon /><Alert.Title>{$t('git.historyFailed')}</Alert.Title><Alert.Description><span class="font-mono text-xs break-words text-foreground">{commitsQuery.error.message}</span><Button variant="outline" size="sm" class="mt-2" onclick={() => commitsQuery.refetch()}><ArrowClockwiseIcon data-icon="inline-start" />{$t('common.retry')}</Button></Alert.Description></Alert.Root>
{:else if !commitsQuery.data}
  <div role="status" aria-label={$t('common.loading')} class="space-y-3 p-4">{#each [70, 52, 64, 45, 58] as width}<div class="space-y-1.5"><Skeleton class="h-3.5" style="width: {width}%" /><Skeleton class="h-3 w-[40%]" /></div>{/each}</div>
{:else if !commits.length}
  <p class="px-10 py-3 text-xs text-muted-foreground">{$t('git.noCommits')}</p>
{:else}
  <div class="px-2 pb-2" style:--graph-w={geometry.width + 'px'}>
    {#each days as day (day.commits[0].sha)}
      <h3 class="grid h-8 grid-cols-[var(--graph-w)_minmax(0,1fr)] items-center gap-x-2 px-2 text-xs font-medium text-muted-foreground">
        <GitGraphCell slots={rows[day.start - 1]?.after} {geometry} {focus} />
        <span class="flex items-center gap-2">{day.label}<span class="h-px flex-1 bg-border"></span></span>
      </h3>
      <ul aria-label={day.label}>
        {#each day.commits as commit (commit.sha)}
          {@const active = selected === commit.sha}
          {@const row = bySha.get(commit.sha)!}
          <li>
            <button type="button" data-git-row={commit.sha} onclick={() => oncommit(commit.sha)} onpointerenter={(event) => { if (event.pointerType !== 'touch') hover = commit.sha }} onpointerleave={() => { hover = null }}
              aria-expanded={inline ? active : undefined}
              class={['graph-row group relative grid w-full min-w-0 grid-cols-[var(--graph-w)_minmax(0,1fr)_auto] items-center gap-x-2 rounded-item px-2 text-left outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-primary/55 focus-visible:ring-inset', inline ? 'h-[52px]' : 'h-11', !inline && active && 'selected']}>
              <GitGraphCell {row} {geometry} {focus} unpushed={commit.pushed === false} />
              <span class="min-w-0">
                <span class={['block truncate text-13', active && inline && 'font-medium text-heading']}>{commit.subject || $t('git.noSubject')}</span>
                <span class="flex items-center gap-1 text-xs text-muted-foreground"><span class="truncate">{commit.author_name}</span> · <time class="shrink-0 tabular-nums" datetime={commit.authored_at} title={formatDateTime(commit.authored_at, $currentLocale)}>{time.format(new Date(commit.authored_at))}</time>{#if commit.sha === firstPushed && upstream}<span class="ml-1 h-4 truncate rounded-chip border px-1.5 font-mono text-10 leading-[14px]">{upstream}</span>{/if}
                  {#if row.merged.length}
                    <span class="inline-flex shrink-0 items-center gap-1 font-mono text-11"><span class="size-[7px] rounded-full" style:background={laneColor(row.merged[0].color)}></span>{shortSha(commit.parents[1])}{#if row.merged.length > 1} +{row.merged.length - 1}{/if}</span>
                  {/if}
                </span>
              </span>
              {#if !(inline && active)}<span class="font-mono text-11 text-muted-foreground group-hover:text-foreground">{shortSha(commit.sha)}</span>{/if}
            </button>
            {#if inline && active}
              <div class="grid grid-cols-[var(--graph-w)_minmax(0,1fr)] gap-x-2 pl-2">
                <GitGraphCell slots={row.after} {geometry} {focus} />
                <div class="pb-2"><GitCommitDetail {device} {workspaceId} sha={commit.sha} merged={row.merged} inline onopen={(file, files) => onfile(commit.sha, file, files)} onparent={oncommit} /></div>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/each}
    {#if commitsQuery.hasNextPage}
      <div class="grid grid-cols-[var(--graph-w)_minmax(0,1fr)] items-center gap-x-2 px-2">
        <GitGraphCell slots={rows.at(-1)?.after} {geometry} {focus} fade />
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
