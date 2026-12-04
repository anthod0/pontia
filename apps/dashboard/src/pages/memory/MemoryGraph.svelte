<script lang="ts">
  import { t, currentLocale } from '$lib/i18n'
  import { formatRelativeTime } from '$lib/format'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import * as ToggleGroup from '$lib/components/ui/toggle-group'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import CrosshairIcon from 'phosphor-svelte/lib/CrosshairIcon'
  import MinusIcon from 'phosphor-svelte/lib/MinusIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import { useDeviceRuntime } from '../../device/context'
  import type { MemoryKind, MemoryEdit } from '../../api/types'
  import { memoryKinds, memoryKindLabel } from './kinds'
  import GraphCanvas from './GraphCanvas.svelte'
  import GraphDetail from './GraphDetail.svelte'
  let {
    query,
    clearSearch,
    workspaceName,
  }: { query: string; clearSearch: () => void; workspaceName: (id: string | null) => string | null } =
    $props()
  const device = useDeviceRuntime(),
    graph = device.memoryQueries.createGraphQuery(),
    edit = device.memoryQueries.createEditMutation()
  const mobile = $derived(isMobileShell()),
    stack = useMobileStack()
  let layer: string | undefined
  let grouping = $state<'topic' | 'workspace'>('topic'),
    kinds = $state<MemoryKind[]>([])
  let path = $state<string[]>([]),
    peek = $state<string | null>(null)
  let canvas = $state<GraphCanvas>()
  const all = $derived(graph.data?.memories ?? [])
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
    return all.filter((m) => ids.has(m.id))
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
  async function write(change: MemoryEdit) {
    try {
      const { affected } = await edit.mutateAsync(change)
      if (change.action === 'archive' && change.input.archived) close()
      if (
        affected &&
        (change.action === 'unlink' || (change.action === 'archive' && change.input.archived))
      ) {
        const undo: MemoryEdit =
          change.action === 'unlink'
            ? { action: 'link', input: change.input }
            : { action: 'archive', input: { ...change.input, archived: false } }
        toast.success($t(change.action === 'unlink' ? 'graph.unlinked' : 'common.archived'), {
          action: { label: $t('common.undo'), onClick: () => void write(undo) },
        })
      }
      return true
    } catch (error) {
      toast.error((error as Error).message)
      return false
    }
  }
</script>

{#snippet detail()}
  {#if selected}
    {#key selected.id}
      <GraphDetail
        memory={selected}
        {all}
        {related}
        {previous}
        {query}
        {workspaceName}
        {write}
        busy={edit.isPending}
        {close}
        onpeek={(id) => (peek = id)}
        jump={(id) => {
          path = [...path, id]
          peek = null
        }}
        back={() => {
          path = path.slice(0, -1)
          peek = null
        }}
      />
    {/key}
  {/if}
{/snippet}
{#if graph.isError}
  <p role="alert" class="text-destructive">{graph.error.message}</p>
{:else if !graph.data}
  <p role="status">{$t('common.loading')}</p>
{:else}
  <div
    class="relative isolate h-[clamp(360px,calc(100dvh-10.5rem),1100px)] md:h-[clamp(360px,calc(100dvh-14rem),1100px)] overflow-hidden rounded-panel border"
  >
    <GraphCanvas
      bind:this={canvas}
      data={graph.data}
      {grouping}
      {mobile}
      selected={selected?.id ?? null}
      {peek}
      {matches}
      filtering={!!(query || kinds.length)}
      {workspaceName}
      {select}
    />
    <div class="absolute top-3 left-3 flex flex-wrap items-start gap-2">
      <ToggleGroup.Root
        type="single"
        size="sm"
        value={grouping}
        onValueChange={(v) => {
          if (v === 'workspace' || v === 'topic') grouping = v
        }}
        class="graph-glass p-0.5"
      >
        <ToggleGroup.Item value="topic">{$t('graph.topic')}</ToggleGroup.Item><ToggleGroup.Item
          value="workspace"
        >
          {$t('graph.workspace')}
        </ToggleGroup.Item>
      </ToggleGroup.Root>
      {#if query || kinds.length}
        <div class="graph-glass flex items-center gap-1 rounded-action px-2 text-xs">
          {$t('graph.matches', { count: matches.size })}
          <Button
            size="icon-xs"
            variant="ghost"
            aria-label={$t('graph.fitMatches')}
            disabled={!matches.size}
            onclick={() => canvas?.fitMatches()}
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
        class="graph-glass absolute bottom-3 left-3 flex max-w-[calc(100%-4.5rem)] flex-wrap rounded-action p-1"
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
            <span class="size-2 rounded-full" style:background={'var(--kind-' + kind + ')'}></span>{$t(
              memoryKindLabel(kind),
            )}
          </Button>
        {/each}
      </div>
      <div
        class="graph-glass absolute bottom-3 flex rounded-action p-1"
        style:right={selected && !mobile ? '408px' : '12px'}
      >
        {#if !mobile}
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label={$t('graph.zoomOut')}
            onclick={() => canvas?.zoom(0.8)}
          >
            <MinusIcon />
          </Button>
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label={$t('graph.zoomIn')}
            onclick={() => canvas?.zoom(1.25)}
          >
            <PlusIcon />
          </Button>
        {/if}
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label={$t('graph.fit')}
          onclick={() => canvas?.fitAll()}
        >
          <CrosshairIcon />
        </Button>
      </div>
    {/if}
    {#if selected}
      {#if mobile}
        <div class="graph-glass absolute inset-x-2 bottom-2 space-y-2 rounded-sheet p-3">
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
          class="graph-glass absolute inset-y-3 right-3 w-96 overflow-y-auto rounded-panel"
          aria-label={$t('graph.detail')}
        >
          {@render detail()}
        </aside>
      {/if}
    {/if}
  </div>
{/if}
