<script lang="ts">
  import { Skeleton } from '$lib/components/ui/skeleton'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { t, currentLocale } from '$lib/i18n'
  import { formatRelativeTime } from '$lib/format'
  import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import GraphTimeline from './GraphTimeline.svelte'
  import { memoryTime } from './graph'
  import { day, ranges, timeWindow, type GraphRange } from './graphTime'
  import * as ToggleGroup from '$lib/components/ui/toggle-group'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import CrosshairIcon from 'phosphor-svelte/lib/CrosshairIcon'

  import XIcon from 'phosphor-svelte/lib/XIcon'
  import { useDeviceRuntime } from '../../device/context'
  import type { MemoryKind, MemoryEdit } from '../../api/types'
  import { memoryKinds, memoryKindLabel } from './kinds'
  import GraphCanvas from './GraphCanvas.svelte'
  import MemoryDetail from './MemoryDetail.svelte'
  import GraphLinks from './GraphLinks.svelte'
  let {
    query,
    clearSearch,
    write,
    busy,
    workspaceName,
  }: {
    query: string
    clearSearch: () => void
    write: (change: MemoryEdit) => Promise<boolean>
    busy: boolean
    workspaceName: (id: string | null) => string | null
  } = $props()
  const device = useDeviceRuntime(),
    graph = device.memoryQueries.createGraphQuery()
  const mobile = $derived(isMobileShell()),
    stack = useMobileStack()
  let layer: string | undefined
  let kinds = $state<MemoryKind[]>([])
  let path = $state<string[]>([]),
    peek = $state<string | null>(null)
  let canvas = $state<GraphCanvas>()
  const all = $derived(graph.data?.memories ?? [])
  let timeline = $state<GraphTimeline>()
  const today = Date.now()
  const times = $derived(all.map(memoryTime))
  const end = $derived(times.reduce((a, b) => Math.max(a, b), today))
  const earliest = $derived(times.reduce((a, b) => Math.min(a, b), today))
  let range = $state<GraphRange>('all')
  const bounds = $derived(timeWindow(range, earliest, end))
  let focus = $state(today)
  function seek(value: number) {
    focus = Math.max(bounds.start, Math.min(end, value))
  }
  function travel(value: number) {
    timeline?.pause()
    seek(value)
  }
  function jump(value: number) {
    if (value < bounds.start) range = 'all'
    travel(value)
  }
  function changeRange(value: string) {
    if (!value) return
    range = value as GraphRange
    travel(focus < bounds.start ? end : focus)
  }
  const count = $derived(times.filter((time) => time >= bounds.start && time <= focus).length)
  const selected = $derived(all.find((m) => m.id === path.at(-1)))
  const previous = $derived(all.find((m) => m.id === path.at(-2)))
  const related = $derived.by(() => {
    if (!selected || !graph.data) return []
    const ids = new Set(
      graph.data.edges.flatMap((e) =>
        e.memory_a_id === selected.id
          ? [e.memory_b_id]
          : e.memory_b_id === selected.id
            ? [e.memory_a_id]
            : [],
      ),
    )
    return all.filter((m) => ids.has(m.id)).sort((a, b) => memoryTime(a) - memoryTime(b))
  })
  const matches = $derived(
    new Set(
      all
        .filter(
          (m) =>
            (!kinds.length || kinds.includes(m.kind)) &&
            [m.content, ...m.keywords].some((v) => v.toLowerCase().includes(query.toLowerCase())),
        )
        .map((m) => m.id),
    ),
  )
  function select(id: string | null) {
    path = id ? [id] : []
    peek = null
  }
  function close() {
    if (layer) stack?.release(layer)
    select(null)
  }

  async function writeDetail(change: MemoryEdit) {
    const saved = await write(change)
    if (saved && change.action === 'archive' && change.input.archived) close()
    return saved
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key === 'Escape' && selected && !layer && !event.defaultPrevented) close()
  }}
/>

{#snippet detail()}
  {#if selected}
    {#key selected.id}
      <MemoryDetail memory={selected} {query} {workspaceName} {busy} {close} write={writeDetail}>
        {#snippet header()}
          {#if previous}
            <Button
              variant="ghost"
              size="sm"
              class="max-w-full"
              onclick={() => {
                jump(memoryTime(previous!))
                path = path.slice(0, -1)
                peek = null
              }}
            >
              <ArrowLeftIcon /><span class="truncate">{previous.content}</span>
            </Button>
          {/if}
        {/snippet}
        {#snippet links()}
          <GraphLinks
            memory={selected}
            {all}
            {related}
            {write}
            {busy}
            onpeek={(id) => (peek = id)}
            jump={(id) => {
              jump(memoryTime(all.find((m) => m.id === id)!))
              path = [...path, id]
              peek = null
            }}
          />
          <Button class="w-full" size="sm" onclick={() => jump(memoryTime(selected!))}>
            {$t('graph.jumpTime')}
          </Button>
        {/snippet}
      </MemoryDetail>
    {/key}
  {/if}
{/snippet}
{#if graph.isError}
  <ErrorToast message={graph.error.message} retry={() => graph.refetch()} />
{:else if !graph.data}
  <Skeleton role="status" aria-label={$t('common.loading')} class="h-[clamp(360px,calc(100dvh-10.5rem),1100px)] w-full rounded-panel md:h-[clamp(360px,calc(100dvh-14rem),1100px)]" />
{:else}
  <div
    class="@container relative isolate h-[clamp(360px,calc(100dvh-10.5rem),1100px)] md:h-[clamp(360px,calc(100dvh-14rem),1100px)] overflow-hidden rounded-panel border"
  >
    <GraphCanvas
      bind:this={canvas}
      data={graph.data}
      time={focus}
      start={bounds.start}
      span={bounds.span}
      seek={travel}
      {mobile}
      selected={selected?.id ?? null}
      {peek}
      {matches}
      filtering={!!(query || kinds.length)}
      {select}
    />
    <div class="pointer-events-none absolute top-3 left-4">
      <h3 class="text-xl font-semibold tracking-tight text-heading sm:text-2xl">
        {new Date(focus).toLocaleDateString($currentLocale, {
          year: 'numeric',
          month: 'long',
          day: 'numeric',
        })}
      </h3>
      <p class="text-xs text-muted-foreground">
        {new Date(focus).toLocaleDateString($currentLocale, { weekday: 'short' })} · {$t(
          bounds.span <= day ? 'graph.inViewHours' : 'graph.inView',
          { count, days: Math.ceil(bounds.span / day), hours: 24 },
        )}
      </p>
      <ToggleGroup.Root type="single" size="sm" value={range} onValueChange={changeRange}
        aria-label={$t('graph.timeRange')} class="graph-glass pointer-events-auto mt-2 w-fit">
        {#each ranges as option}
          <ToggleGroup.Item value={option} class="px-2 text-xs">{$t(`graph.range.${option}`)}</ToggleGroup.Item>
        {/each}
      </ToggleGroup.Root>
    </div>
    <div class="absolute top-3 right-3 flex flex-col items-end gap-2">
      <Button
        size="sm"
        variant="ghost"
        class="graph-glass rounded-full"
        onclick={() => canvas?.reset()}
      >
        {$t('graph.reset')}
      </Button>
      {#if query || kinds.length}
        <div class="graph-glass flex items-center gap-1 rounded-action px-2 text-xs">
          {$t('graph.matches', { count: matches.size })}
          <Button
            size="icon-xs"
            variant="ghost"
            aria-label={$t('graph.latestMatch')}
            disabled={!matches.size}
            onclick={() =>
              jump(Math.max(...all.filter((m) => matches.has(m.id)).map(memoryTime)))}
          >
            <CrosshairIcon />
          </Button>
          <Button
            size="icon-xs"
            variant="ghost"
            aria-label={$t('common.clear')}
            onclick={() => {
              clearSearch()
              kinds = []
            }}
          >
            <XIcon />
          </Button>
        </div>
      {/if}
    </div>
    {#if !mobile || !selected}
      <div
        class="graph-glass absolute bottom-20 right-2 flex max-w-full flex-wrap rounded-panel p-0.5 sm:right-3"
      >
        {#each memoryKinds as kind}
          <Button
            size="xs"
            variant="ghost"
            aria-pressed={kinds.includes(kind)}
            class={kinds.length && !kinds.includes(kind) ? 'opacity-40' : ''}
            onclick={() =>
              (kinds = kinds.includes(kind) ? kinds.filter((k) => k !== kind) : [...kinds, kind])}
          >
            <span class="size-2 rounded-full" style:background={'var(--kind-' + kind + ')'}
            ></span>{$t(memoryKindLabel(kind))}
          </Button>
        {/each}
        <span class="inline-flex items-center gap-1 px-2 text-xs text-muted-foreground">
          <i class="size-2 rounded-full border border-current"></i>{$t('graph.pending')}
        </span>
      </div>
      <div
        class="pointer-events-none absolute bottom-20 left-3 hidden rounded-full px-3 py-1 text-xs text-muted-foreground @min-[950px]:block graph-glass"
      >
        {$t('graph.hints')}
      </div>
    {/if}
    <GraphTimeline bind:this={timeline} {times} time={focus} start={bounds.start} {end} {today} {seek} />
    {#if selected}
      {#if mobile}
        <div class="graph-glass absolute inset-x-2 bottom-20 space-y-2 rounded-sheet p-3">
          <div class="flex items-center justify-between">
            <Badge variant="outline">{$t(memoryKindLabel(selected.kind))}</Badge><Button
              size="icon-xs"
              variant="ghost"
              aria-label={$t('common.close')}
              onclick={close}
            >
              <XIcon />
            </Button>
          </div>
          <p class="line-clamp-3">{selected.content}</p>
          <div class="flex items-center justify-between gap-2">
            <span class="truncate text-xs text-muted-foreground">
              {workspaceName(selected.workspace_id) ?? $t('graph.noWorkspace')} · {formatRelativeTime(
                selected.updated_at,
                $currentLocale,
              )}
            </span>
            <Button
              size="sm"
              onclick={() => {
                layer = stack?.open({
                  title: $t('graph.detail'),
                  content: detail,
                  dismiss: () => {
                    layer = undefined
                  },
                })
              }}
            >
              {$t('graph.detail')}
            </Button>
          </div>
        </div>
      {:else}
        <aside
          class="graph-glass absolute top-14 right-3 max-h-[calc(100%-11rem)] w-[min(340px,45%)] overflow-y-auto rounded-panel"
          aria-label={$t('graph.detail')}
        >
          {@render detail()}
        </aside>
      {/if}
    {/if}
  </div>
{/if}
