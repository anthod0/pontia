<script lang="ts">
  import type { Snippet } from 'svelte'
  import { t, currentLocale } from '$lib/i18n'
  import { formatDateTime, formatRelativeTime } from '$lib/format'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import * as Select from '$lib/components/ui/select'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Input } from '$lib/components/ui/input'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { createCopyFeedback } from '$lib/copyFeedback.svelte'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import type { MemoryView, MemoryEdit, MemoryKind, MemoryImportance } from '../../api/types'
  import { memoryTime } from './graph'
  import { memoryKinds, memoryKindLabel } from './kinds'
  let {
    memory,
    query,
    workspaceName,
    write,
    busy,
    close,
    header,
    links,
    body,
  }: {
    memory: MemoryView
    query: string
    workspaceName: (id: string | null) => string | null
    write: (edit: MemoryEdit) => Promise<boolean>
    busy: boolean
    close?: () => void
    header?: Snippet
    links?: Snippet
    body?: Snippet
  } = $props()
  let editing = $state(false),
    content = $state(''),
    keywords = $state(''),
    kind = $state<MemoryKind>('fact'),
    importance = $state<MemoryImportance>('normal')
  const importanceLabels = { low: 'graph.low', normal: 'graph.normal', high: 'graph.high' } as const
  const copy = createCopyFeedback()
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
  {@render header?.()}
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
      {#if close}
        <Button size="icon-sm" variant="ghost" aria-label={$t('common.close')} onclick={close}>
          <XIcon />
        </Button>
      {/if}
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
    <p class="whitespace-pre-wrap break-words text-[15px] leading-relaxed">{#if body}{@render body()}{:else}{memory.content}{/if}</p>
    <div class="flex flex-wrap gap-1">
      {#each memory.keywords as k}<Badge
          variant="outline"
          class={query && k.toLowerCase().includes(query.toLowerCase()) ? 'bg-primary/20' : ''}
        >
          {k}
        </Badge>{/each}
    </div>
    <p class="text-xs text-muted-foreground">
      {workspaceName(memory.workspace_id) ?? $t('graph.noWorkspace')} ·
      {#if links}{new Date(memoryTime(memory)).toLocaleDateString($currentLocale, {
          dateStyle: 'full',
        })}
      {:else}{$t('common.updated')} {formatRelativeTime(memory.updated_at, $currentLocale)}{/if}
    </p>
    {@render links?.()}
    {#snippet metadata()}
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
    {/snippet}
    {#if links}<details class="text-xs">
        <summary class="cursor-pointer text-muted-foreground">
          {$t('graph.recordInfo')}
        </summary>{@render metadata()}
      </details>{:else}{@render metadata()}{/if}
  {/if}
</div>
