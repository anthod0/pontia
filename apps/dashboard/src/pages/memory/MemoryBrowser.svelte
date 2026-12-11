<script lang="ts">
  import { t, currentLocale } from '$lib/i18n'
  import { formatDateTime, formatRelativeTime } from '$lib/format'
  import { useDeviceRuntime } from '../../device/context'
  import { Button } from '$lib/components/ui/button/index.js'
  import { Input } from '$lib/components/ui/input/index.js'
  import { Skeleton } from '$lib/components/ui/skeleton/index.js'
  import * as Alert from '$lib/components/ui/alert/index.js'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import BrainIcon from 'phosphor-svelte/lib/BrainIcon'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import * as Select from '$lib/components/ui/select'
  import { Textarea } from '$lib/components/ui/textarea'
  import { memoryKinds, memoryKindLabel } from './kinds'

  import MemoryDetail from './MemoryDetail.svelte'
  import * as Collapsible from '$lib/components/ui/collapsible'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import { toast } from 'svelte-sonner'
  import { ApiError, isAbortError } from '../../api/errors'
  import type { MemoryEdit, MemoryKind } from '../../api/types'
  import MemoryGraph from './MemoryGraph.svelte'
  import ListBulletsIcon from 'phosphor-svelte/lib/ListBulletsIcon'
  import GraphIcon from 'phosphor-svelte/lib/GraphIcon'
  import * as ToggleGroup from '$lib/components/ui/toggle-group/index.js'
  let view = $state('list')
  const device = useDeviceRuntime()
  const edit = device.memoryQueries.createEditMutation()
  const workspaces = device.workspaceQueries.createWorkspacesQuery()

  let search = $state('')
  let query = $state('')
  let timer: ReturnType<typeof setTimeout> | undefined

  let kind = $state<MemoryKind | 'all'>('all')
  let creating = $state(false)
  let content = $state('')
  let keywords = $state('')

  function closeForm() {
    creating = false
    content = ''
    keywords = ''
  }

  async function createUserMemory() {
    const words = keywords.split(/[,，]/).map(word => word.trim()).filter(Boolean)
    if (await write({ action: 'create', input: { kind: 'user', content, keywords: words } })) {
      closeForm()
    }
  }
  const memories = device.memoryQueries.createMemoriesQuery(
    () => view === 'list' ? query : '',
    () => view === 'list' && kind !== 'all' ? kind : undefined,
  )
  const items = $derived(memories.data?.pages.flatMap((page) => page.memories) ?? [])
  const total = $derived(memories.data?.pages[0]?.total ?? 0)

  function onSearch(value: string): void {
    search = value
    clearTimeout(timer)
    timer = setTimeout(() => query = value.trim(), 250)
  }

  function clearSearch(): void {
    clearTimeout(timer)
    search = ''
    query = ''
  }

  function workspaceName(id: string | null): string | null {
    if (!id) return null
    const found = workspaces.data?.find((item) => item.workspace_id === id)
    return found?.name ?? found?.display_path ?? id
  }

  function highlight(text: string): { text: string, match: boolean }[] {
    if (!query) return [{ text, match: false }]
    const lower = text.toLowerCase(), needle = query.toLowerCase()
    const parts: { text: string, match: boolean }[] = []
    let index = 0
    while (index < text.length) {
      const found = lower.indexOf(needle, index)
      if (found < 0) { parts.push({ text: text.slice(index), match: false }); break }
      if (found > index) parts.push({ text: text.slice(index, found), match: false })
      parts.push({ text: text.slice(found, found + needle.length), match: true })
      index = found + needle.length
    }
    return parts
  }
  async function write(change: MemoryEdit) {
    try {
      const { affected } = await edit.mutateAsync(change)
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
      if (isAbortError(error)) return false
      toast.error(error instanceof ApiError && error.code === 'user_memory_limit' ? $t('memory.userMemoryLimit') : (error as Error).message)
      return false
    }
  }
</script>

{#if creating}
  <form class="mb-4 space-y-2" onsubmit={(event) => { event.preventDefault(); void createUserMemory() }}>
    <label class="block text-sm">{$t('graph.content')}<Textarea bind:value={content} required /></label>
    <label class="block text-sm">{$t('graph.keywords')}<Input bind:value={keywords} required /></label>
    <p class="text-sm text-muted-foreground">{$t('memory.userMemoryLimit')}</p>
    <Button type="submit" disabled={edit.isPending}>{$t('common.save')}</Button>
    <Button type="button" variant="ghost" onclick={closeForm} disabled={edit.isPending}>{$t('common.cancel')}</Button>
  </form>
{:else}
  <Button class="mb-3" variant="outline" onclick={() => creating = true}>{$t('memory.addUserMemory')}</Button>
{/if}

{#if memories.isError}
  <Alert.Root variant="destructive"><WarningCircleIcon class="size-4" /><Alert.Description>{memories.error.message}</Alert.Description></Alert.Root>
{:else if memories.isPending}
  <div class="space-y-3" role="status" aria-label={$t('common.loading')}><Skeleton class="h-9 w-full" /><Skeleton class="h-12 w-full" /><Skeleton class="h-12 w-full" /></div>
{:else if !items.length && !query && kind === 'all'}
  <Empty.Root class="min-h-72">
    <Empty.Header>
      <Empty.Media variant="icon"><BrainIcon /></Empty.Media>
      <Empty.Title>{$t('memory.emptyTitle')}</Empty.Title>
      <Empty.Description>{$t('memory.emptyDescription')}</Empty.Description>
    </Empty.Header>
  </Empty.Root>
{:else}
  <div class="space-y-2">
    {#if view === 'list'}
      <Select.Root type="single" bind:value={kind}>
        <Select.Trigger aria-label={$t('graph.kind')}>{kind === 'all' ? $t('common.all') : $t(memoryKindLabel(kind))}</Select.Trigger>
        <Select.Content>
          <Select.Item value="all" label={$t('common.all')} />
          {#each memoryKinds as k}<Select.Item value={k} label={$t(memoryKindLabel(k))} />{/each}
        </Select.Content>
      </Select.Root>
    {/if}
    <div class="flex items-center gap-3">
      <div class="relative flex-1">
        <MagnifyingGlassIcon class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
        <Input class="pr-8 pl-8" placeholder={$t('memory.searchPlaceholder')} aria-label={$t('memory.search')} value={search} oninput={(event) => onSearch(event.currentTarget.value)} />
        {#if search}
          <button type="button" class="absolute top-1/2 right-1.5 -translate-y-1/2 rounded-tooltip p-0.5 text-muted-foreground hover:bg-muted hover:text-foreground" aria-label={$t('common.clear')} onclick={clearSearch}><XIcon class="size-3.5" /></button>
        {/if}
      </div>
      <p class="shrink-0 text-sm text-muted-foreground" aria-live="polite">{query && view === 'list' ? $t('memory.resultCount', { count: total }) : $t('memory.count', { count: total })}</p>
      <ToggleGroup.Root type="single" size="sm" value={view} onValueChange={(value) => { if(value) view=value }} class="hidden border md:flex" aria-label={$t('memory.views')}>
        <ToggleGroup.Item value="list"><ListBulletsIcon />{$t('graph.list')}</ToggleGroup.Item>
        <ToggleGroup.Item value="graph"><GraphIcon />{$t('graph.graph')}</ToggleGroup.Item>
      </ToggleGroup.Root>
      <Button class="md:hidden" variant="outline" size="icon" aria-label={$t(view === 'list' ? 'graph.graph' : 'graph.list')} onclick={() => view = view === 'list' ? 'graph' : 'list'}>
        {#if view === 'list'}<GraphIcon />{:else}<ListBulletsIcon />{/if}
      </Button>
    </div>

    {#if view === 'graph'}
      <MemoryGraph {write} busy={edit.isPending} {query} {clearSearch} {workspaceName} />
    {:else if !items.length}
      <Empty.Root class="min-h-64">
        <Empty.Header>
          <Empty.Title>{$t('memory.noMatchTitle')}</Empty.Title>
          <Empty.Description>{$t('memory.noMatchDescription')}</Empty.Description>
        </Empty.Header>
        <Empty.Content><Button size="sm" variant="outline" onclick={() => { clearSearch(); kind = 'all' }}>{kind === 'all' ? $t('memory.clearSearch') : $t('common.clear')}</Button></Empty.Content>
      </Empty.Root>
    {:else}
      <ul class="divide-y" aria-label={$t('memory.entries')}>
        {#each items as memory (memory.id)}
          {@const workspace = workspaceName(memory.workspace_id)}
          {#snippet body()}
            {#each highlight(memory.content) as part}{#if part.match}<mark class="rounded-tooltip bg-primary/15 px-0.5 text-foreground">{part.text}</mark>{:else}{part.text}{/if}{/each}
          {/snippet}
          <li>
            <Collapsible.Root>
              <Collapsible.Trigger class="group flex min-h-11 w-full items-center gap-2 rounded-action px-2 text-left hover:bg-muted/60 focus-visible:outline-ring sm:gap-3">
                <CaretRightIcon class="size-3.5 shrink-0 text-muted-foreground group-data-[state=open]:rotate-90" />
                <span class="min-w-0 flex-1 truncate text-sm">{@render body()}</span>
                <span class="flex shrink-0 items-center gap-1.5 text-xs text-muted-foreground">
                  <span class="size-2 rounded-full" style:background={'var(--kind-' + memory.kind + ')'}></span>
                  {$t(memoryKindLabel(memory.kind))}
                </span>
                {#if workspace}
                  <span class="hidden max-w-32 truncate text-xs text-muted-foreground sm:block">{workspace}</span>
                {/if}
                <time
                  class="hidden shrink-0 text-xs text-muted-foreground sm:block"
                  datetime={memory.updated_at}
                  title={formatDateTime(memory.updated_at, $currentLocale)}
                >{formatRelativeTime(memory.updated_at, $currentLocale)}</time>
              </Collapsible.Trigger>
              <Collapsible.Content>
                {#snippet child({ props, open })}
                  <div {...props} class="rounded-panel bg-muted/30">
                    {#if open}
                      <MemoryDetail {memory} {query} {workspaceName} {write} {body} busy={edit.isPending} />
                    {/if}
                  </div>
                {/snippet}
              </Collapsible.Content>
            </Collapsible.Root>
          </li>
        {/each}
      </ul>
      {#if memories.hasNextPage}
        <div class="flex justify-center pt-2">
          <Button variant="outline" disabled={memories.isFetchingNextPage} onclick={() => memories.fetchNextPage()}>{memories.isFetchingNextPage ? $t('common.loading') : $t('common.loadMore')}</Button>
        </div>
      {/if}
    {/if}
  </div>
{/if}
