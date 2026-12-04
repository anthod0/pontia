<script lang="ts">
  import { t, currentLocale } from '$lib/i18n'
  import { formatDateTime, formatRelativeTime } from '$lib/format'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import * as Select from '$lib/components/ui/select'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Input } from '$lib/components/ui/input'
  import * as Popover from '$lib/components/ui/popover'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { createCopyFeedback } from '$lib/copyFeedback.svelte'
  import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import LinkBreakIcon from 'phosphor-svelte/lib/LinkBreakIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import type { MemoryView, MemoryEdit, MemoryKind, MemoryImportance } from '../../api/types'
  import { memoryKinds, memoryKindLabel } from './kinds'
  let {
    memory,
    all,
    related,
    previous,
    query,
    workspaceName,
    write,
    busy,
    close,
    onpeek,
    jump,
    back,
  }: {
    memory: MemoryView
    all: MemoryView[]
    related: MemoryView[]
    previous?: MemoryView
    query: string
    workspaceName: (id: string | null) => string | null
    write: (edit: MemoryEdit) => Promise<boolean>
    busy: boolean
    close: () => void
    onpeek: (id: string | null) => void
    jump: (id: string) => void
    back: () => void
  } = $props()
  let editing = $state(false),
    picker = $state(false),
    search = $state(''),
    content = $state(''),
    keywords = $state(''),
    kind = $state<MemoryKind>('fact'),
    importance = $state<MemoryImportance>('normal')
  const importanceLabels = { low: 'graph.low', normal: 'graph.normal', high: 'graph.high' } as const
  const copy = createCopyFeedback()
  const shared = (other: MemoryView) => other.keywords.filter((k) => memory.keywords.includes(k))
  const candidates = $derived(
    all
      .filter(
        (m) =>
          m.id !== memory.id &&
          !related.some((n) => n.id === m.id) &&
          [m.content, ...m.keywords].some((s) => s.toLowerCase().includes(search.toLowerCase())),
      )
      .sort((a, b) => shared(b).length - shared(a).length),
  )
  const edge = (id: string) => ({ memory_a_id: memory.id, memory_b_id: id })
  function begin() {
    content = memory.content
    keywords = memory.keywords.join(', ')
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
          keywords: keywords
            .split(/[,，]/)
            .map((k) => k.trim())
            .filter(Boolean),
          occurred_at: memory.occurred_at,
          sources: memory.sources,
        },
      })
    )
      editing = false
  }
</script>

<div class="space-y-4 p-4">
  {#if previous}<Button variant="ghost" size="sm" class="max-w-full" onclick={back}>
      <ArrowLeftIcon /><span class="truncate">{previous.content}</span>
    </Button>{/if}
  <div class="flex flex-wrap items-center gap-1">
    <Badge variant="outline">
      <span class="size-2 rounded-full" style:background={'var(--kind-' + memory.kind + ')'}></span>{$t(
        memoryKindLabel(memory.kind),
      )}
    </Badge>
    {#if memory.importance !== 'normal'}<Badge variant="secondary">
        {$t(importanceLabels[memory.importance])}
      </Badge>{/if}
    {#if !memory.organized}<Badge variant="outline">{$t('graph.pending')}</Badge>{/if}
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
              aria-label={$t('graph.more')}
            >
              <DotsThreeIcon />
            </Button>{/snippet}
        </DropdownMenu.Trigger><DropdownMenu.Content align="end">
          <DropdownMenu.Item onSelect={() => void copy.copy(memory.id)}>
            {$t('graph.copyId')}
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
      <Button size="icon-sm" variant="ghost" aria-label={$t('common.close')} onclick={close}>
        <XIcon />
      </Button>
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
        <span>{$t('graph.kind')}</span>
        <Select.Root type="single" bind:value={kind}>
          <Select.Trigger aria-label={$t('graph.kind')}>{$t(memoryKindLabel(kind))}</Select.Trigger>
          <Select.Content>
            {#each memoryKinds as k}<Select.Item value={k} label={$t(memoryKindLabel(k))} />{/each}
          </Select.Content>
        </Select.Root>
      </div>
      <label class="block text-sm">
        {$t('graph.content')}<Textarea bind:value={content} rows={5} />
      </label>
      <label class="block text-sm">{$t('graph.keywords')}<Input bind:value={keywords} /></label>
      <div class="space-y-1 text-sm">
        <span>{$t('graph.importance')}</span>
        <Select.Root type="single" bind:value={importance}>
          <Select.Trigger aria-label={$t('graph.importance')}>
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
      <p class="text-xs text-muted-foreground">{$t('graph.editHint')}</p>
      <div class="flex justify-end gap-2">
        <Button size="sm" variant="ghost" onclick={() => (editing = false)}>
          {$t('common.cancel')}
        </Button><Button size="sm" type="submit" disabled={busy || !content.trim() || !keywords.trim()}>
          {$t('common.save')}
        </Button>
      </div>
    </form>
  {:else}
    <p class="whitespace-pre-wrap break-words text-[15px] leading-relaxed">{memory.content}</p>
    <div class="flex flex-wrap gap-1">
      {#each memory.keywords as k}<Badge
          variant="outline"
          class={query && k.toLowerCase().includes(query.toLowerCase()) ? 'bg-primary/20' : ''}
        >
          {k}
        </Badge>{/each}
    </div>
    <p class="text-xs text-muted-foreground">
      {workspaceName(memory.workspace_id) ?? $t('graph.noWorkspace')} · {$t('common.updated')}
      {formatRelativeTime(memory.updated_at, $currentLocale)}
    </p>
    <div class="flex items-center justify-between border-t pt-3">
      <h3 class="text-sm font-medium">{$t('graph.links', { count: related.length })}</h3>
      <Popover.Root bind:open={picker}>
        <Popover.Trigger>
          {#snippet child({ props })}<Button {...props} size="sm" variant="ghost">
              <PlusIcon />{$t('graph.link')}
            </Button>{/snippet}
        </Popover.Trigger><Popover.Content role="dialog" aria-label={$t('graph.find')} align="end" class="max-w-[90vw] space-y-2">
          <Input bind:value={search} placeholder={$t('graph.find')} aria-label={$t('graph.find')} />
          <div class="max-h-56 overflow-y-auto">
            {#each candidates as m (m.id)}<Button
                variant="ghost"
                class="h-auto w-full justify-start whitespace-normal py-2 text-left"
                disabled={busy}
                onclick={async () => {
                  if (await write({ action: 'link', input: edge(m.id) })) {
                    picker = false
                    search = ''
                  }
                }}
              >
                <span class="line-clamp-2">{m.content}</span>
              </Button>{:else}<p class="p-2 text-sm text-muted-foreground">
                {$t('graph.noCandidates')}
              </p>{/each}
          </div>
        </Popover.Content>
      </Popover.Root>
    </div>
    <ul class="divide-y">
      {#each related as m (m.id)}
        <li
          class="group flex items-center gap-1"
          onpointerenter={() => onpeek(m.id)}
          onpointerleave={() => onpeek(null)}
          onfocusin={() => onpeek(m.id)}
          onfocusout={() => onpeek(null)}
        >
          <button
            class="flex min-w-0 flex-1 items-start gap-2 py-2 text-left"
            onclick={() => jump(m.id)}
          >
            <span
              class="mt-1.5 size-2 shrink-0 rounded-full"
              style:background={'var(--kind-' + m.kind + ')'}
            ></span>
            <span>
              <span class="line-clamp-2 text-sm">{m.content}</span><span
                class="text-xs text-muted-foreground"
              >
                {shared(m).length
                  ? $t('graph.shared', { words: shared(m).join(', ') })
                  : (workspaceName(m.workspace_id) ?? $t('graph.noWorkspace'))}
              </span>
            </span>
          </button>
          <Button
            size="icon-xs"
            variant="ghost"
            class="md:opacity-0 md:group-hover:opacity-100 md:group-focus-within:opacity-100"
            aria-label={$t('graph.unlink')}
            disabled={busy}
            onclick={() => void write({ action: 'unlink', input: edge(m.id) })}
          >
            <LinkBreakIcon />
          </Button>
        </li>
      {:else}<li class="text-sm text-muted-foreground">{$t('graph.noLinks')}</li>{/each}
    </ul>
    <dl
      class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-2 border-t pt-3 text-xs break-all [&_dt]:text-muted-foreground"
    >
      <dt>{$t('graph.workspace')}</dt>
      <dd>{workspaceName(memory.workspace_id) ?? $t('graph.noWorkspace')}</dd>
      {#if memory.session_id}<dt>{$t('graph.session')}</dt>
        <dd>{memory.session_id}</dd>{/if}
      <dt>{$t('graph.recorded')}</dt>
      <dd>{formatDateTime(memory.created_at, $currentLocale)} · {memory.created_by}</dd>
      {#if memory.occurred_at}<dt>{$t('graph.occurred')}</dt>
        <dd>{formatDateTime(memory.occurred_at, $currentLocale)}</dd>{/if}
      <dt>{$t('graph.read')}</dt>
      <dd>
        {memory.last_read_at
          ? formatRelativeTime(memory.last_read_at, $currentLocale)
          : $t('graph.never')}
      </dd>
      {#if memory.sources}<dt>{$t('graph.sources')}</dt>
        <dd>{memory.sources}</dd>{/if}
      <dt>ID</dt>
      <dd class="font-mono">{memory.id}</dd>
    </dl>
  {/if}
</div>
