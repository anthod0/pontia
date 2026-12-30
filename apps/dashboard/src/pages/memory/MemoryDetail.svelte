<script lang="ts">
  import type { Snippet } from 'svelte'
  import { t, currentLocale } from '$lib/i18n'
  import { formatDateTime, formatRelativeTime } from '$lib/format'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import * as Select from '$lib/components/ui/select'
  import { Textarea } from '$lib/components/ui/textarea'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { createCopyFeedback } from '$lib/copyFeedback.svelte'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon'
  import type { MemoryView, MemoryEdit, MemoryKind, MemoryImportance } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import MemoryLinks from './MemoryLinks.svelte'
  import { memoryKinds, memoryKindLabel } from './kinds'
  let {
    origin,
    workspaceName,
    write,
    busy,
    body,
  }: {
    origin: MemoryView
    workspaceName: (id: string | null) => string | null
    write: (edit: MemoryEdit) => Promise<boolean>
    busy: boolean
    body: Snippet
  } = $props()
  const connections = useDeviceRuntime().memoryQueries.createConnectionsQuery()
  let path = $state<string[]>([])
  const all = $derived(connections.data?.memories ?? [])
  const memory = $derived(all.find((m) => m.id === path.at(-1)) ?? origin)
  const previous = $derived(all.find((m) => m.id === path.at(-2)) ?? origin)
  let editing = $state(false),
    content = $state(''),
    kind = $state<MemoryKind>('fact'),
    importance = $state<MemoryImportance>('normal')
  const importanceLabels = { low: 'memory.low', normal: 'memory.normal', high: 'memory.high' } as const
  const copy = createCopyFeedback()
  function begin() {
    content = memory.content
    kind = memory.kind
    importance = memory.importance
    editing = true
  }
  async function save() {
    if (
      await write({
        action: 'update',
        input: {
          id: memory.id,
          kind,
          content,
          importance,
          occurred_at: memory.occurred_at,
          sources: memory.sources,
        },
      })
    )
      editing = false
  }
</script>

<div class="space-y-4 p-4">
  {#if memory.id !== origin.id && !editing}
    <Button variant="ghost" size="sm" class="max-w-full" onclick={() => path.pop()}>
      <ArrowLeftIcon /><span class="truncate">{previous.content}</span>
    </Button>
  {/if}
  <div class="flex flex-wrap items-center gap-1">
    <Badge variant="outline">
      <span class="size-2 rounded-full" style:background={'var(--kind-' + memory.kind + ')'}></span>{$t(
        memoryKindLabel(memory.kind),
      )}
    </Badge>
    {#if memory.importance !== 'normal'}<Badge variant="secondary">
        {$t(importanceLabels[memory.importance])}
      </Badge>{/if}
    {#if !memory.organized}<Badge variant="outline">{$t('memory.pending')}</Badge>{/if}
    <div class="ml-auto flex">
      {#if !editing}<Button size="sm" variant="ghost" onclick={begin}>
          <PencilSimpleIcon />{$t('common.edit')}
        </Button>{/if}
      <DropdownMenu.Root>
        <DropdownMenu.Trigger>
          {#snippet child({ props })}<Button
              {...props}
              size="icon-sm"
              variant="ghost"
              aria-label={$t('memory.more')}
            >
              <DotsThreeVerticalIcon />
            </Button>{/snippet}
        </DropdownMenu.Trigger><DropdownMenu.Content align="end">
          <DropdownMenu.Item onSelect={() => void copy.copy(memory.id)}>
            {$t('memory.copyId')}
          </DropdownMenu.Item>
          <DropdownMenu.Item
            variant="destructive"
            disabled={busy}
            onSelect={() => void write({ action: 'archive', input: { id: memory.id, archived: true } })}
          >
            {$t('common.archive')}
          </DropdownMenu.Item>
        </DropdownMenu.Content>
      </DropdownMenu.Root>
    </div>
  </div>
  {#if editing}
    <form
      class="space-y-3"
      onsubmit={(e) => {
        e.preventDefault()
        void save()
      }}
    >
      <div class="space-y-1 text-sm">
        <span>{$t('memory.kind')}</span>
        <Select.Root type="single" bind:value={kind}>
          <Select.Trigger aria-label={$t('memory.kind')}>{$t(memoryKindLabel(kind))}</Select.Trigger>
          <Select.Content>
            {#each memoryKinds as k}<Select.Item value={k} label={$t(memoryKindLabel(k))} />{/each}
          </Select.Content>
        </Select.Root>
      </div>
      <label class="block text-sm">
        {$t('memory.content')}<Textarea bind:value={content} rows={5} />
      </label>
      <div class="space-y-1 text-sm">
        <span>{$t('memory.importance')}</span>
        <Select.Root type="single" bind:value={importance}>
          <Select.Trigger aria-label={$t('memory.importance')}>
            {$t(importanceLabels[importance])}
          </Select.Trigger>
          <Select.Content>
            {#each ['low', 'normal', 'high'] as level}<Select.Item
                value={level}
                label={$t(importanceLabels[level as MemoryImportance])}
              />{/each}
          </Select.Content>
        </Select.Root>
      </div>
      <p class="text-xs text-muted-foreground">{$t('memory.editHint')}</p>
      <div class="flex justify-end gap-2">
        <Button size="sm" variant="ghost" onclick={() => (editing = false)}>
          {$t('common.cancel')}
        </Button><Button size="sm" type="submit" disabled={busy || !content.trim()}>
          {$t('common.save')}
        </Button>
      </div>
    </form>
  {:else}
    <p class="whitespace-pre-wrap break-words text-[15px] leading-relaxed">{#if memory.id === origin.id}{@render body()}{:else}{memory.content}{/if}</p>
    <p class="text-xs text-muted-foreground">
      {workspaceName(memory.workspace_id) ?? $t('memory.noWorkspace')} ·
      {$t('common.updated')} {formatRelativeTime(memory.updated_at, $currentLocale)}
    </p>
    {#if connections.isError}
      <p class="text-sm text-destructive">{connections.error.message}</p>
    {:else if connections.data}
      <MemoryLinks {memory} {all} edges={connections.data.edges} {write} {busy} jump={(id) => path.push(id)} />
    {:else}
      <p role="status">{$t('common.loading')}</p>
    {/if}
    <dl
      class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-2 border-t pt-3 text-xs break-all [&_dt]:text-muted-foreground"
    >
      <dt>{$t('memory.workspace')}</dt>
      <dd>{workspaceName(memory.workspace_id) ?? $t('memory.noWorkspace')}</dd>
      {#if memory.session_id}<dt>{$t('memory.session')}</dt>
        <dd>{memory.session_id}</dd>{/if}
      <dt>{$t('memory.recorded')}</dt>
      <dd>{formatDateTime(memory.created_at, $currentLocale)} · {memory.created_by}</dd>
      {#if memory.occurred_at}<dt>{$t('memory.occurred')}</dt>
        <dd>{formatDateTime(memory.occurred_at, $currentLocale)}</dd>{/if}
      <dt>{$t('memory.read')}</dt>
      <dd>
        {memory.last_read_at
          ? formatRelativeTime(memory.last_read_at, $currentLocale)
          : $t('memory.never')}
      </dd>
      {#if memory.sources}<dt>{$t('memory.sources')}</dt>
        <dd>{memory.sources}</dd>{/if}
      <dt>ID</dt>
      <dd class="font-mono">{memory.id}</dd>
    </dl>
  {/if}
</div>
