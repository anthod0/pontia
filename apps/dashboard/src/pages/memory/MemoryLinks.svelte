<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Popover from '$lib/components/ui/popover'
  import LinkBreakIcon from 'phosphor-svelte/lib/LinkBreakIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import type { MemoryView, MemoryEdit, MemoryEdge } from '../../api/types'
  let {
    memory,
    all,
    edges,
    write,
    busy,
    jump,
  }: {
    memory: MemoryView
    all: MemoryView[]
    edges: MemoryEdge[]
    write: (edit: MemoryEdit) => Promise<boolean>
    busy: boolean
    jump: (id: string) => void
  } = $props()
  const day = 86_400_000
  function memoryTime(m: MemoryView) {
    return Date.parse(m.occurred_at ?? m.created_at)
  }
  const ids = $derived.by(() => {
    const ids = new Set<string>()
    for (const edge of edges) {
      if (edge.memory_a_id === memory.id) ids.add(edge.memory_b_id)
      if (edge.memory_b_id === memory.id) ids.add(edge.memory_a_id)
    }
    return ids
  })
  const related = $derived(all.filter((m) => ids.has(m.id)).sort((a, b) => memoryTime(a) - memoryTime(b)))
  let picker = $state(false),
    search = $state('')
  const candidates = $derived(
    all
      .filter(
        (m) =>
          m.id !== memory.id &&
          !ids.has(m.id) &&
          m.content.toLowerCase().includes(search.toLowerCase()),
      )
      .sort((a, b) => memoryTime(b) - memoryTime(a)),
  )
  const edge = (id: string) => ({ memory_a_id: memory.id, memory_b_id: id })
</script>

<div class="flex items-center justify-between border-t pt-3">
  <h3 class="text-sm font-medium">{$t('memory.links', { count: related.length })}</h3>
  <Popover.Root bind:open={picker}>
    <Popover.Trigger>
      {#snippet child({ props })}<Button {...props} size="sm" variant="ghost">
          <PlusIcon />{$t('memory.link')}
        </Button>{/snippet}
    </Popover.Trigger><Popover.Content
      role="dialog"
      aria-label={$t('memory.find')}
      align="end"
      class="max-w-[90vw] space-y-2"
    >
      <Input bind:value={search} placeholder={$t('memory.find')} aria-label={$t('memory.find')} />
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
            {$t('memory.noCandidates')}
          </p>{/each}
      </div>
    </Popover.Content>
  </Popover.Root>
</div>
<p class="text-xs text-muted-foreground">
  {$t('memory.chronology', {
    early: related.filter((m) => memoryTime(m) < memoryTime(memory)).length,
    later: related.filter((m) => memoryTime(m) > memoryTime(memory)).length,
  })}
</p>
<ul class="max-h-48 overflow-y-auto">
  {#each related as m (m.id)}
    {@const delta = Math.round((memoryTime(m) - memoryTime(memory)) / day)}
    <li class="group flex items-center gap-1">
      <button
        class="flex min-w-0 flex-1 items-start gap-2 py-2 text-left"
        onclick={() => jump(m.id)}
      >
        <span
          class="mt-1.5 size-2 shrink-0 rounded-full"
          style:background={'var(--kind-' + m.kind + ')'}
        ></span>
        <span class="min-w-0 flex-1 truncate text-sm">{m.content}</span>
        <span class="shrink-0 font-mono text-xs text-muted-foreground">
          {delta === 0
            ? $t('memory.sameDay')
            : $t('memory.dayOffset', { count: (delta > 0 ? '+' : '') + delta })}
        </span>
      </button>
      <Button
        size="icon-xs"
        variant="ghost"
        class="md:opacity-0 md:group-hover:opacity-100 md:group-focus-within:opacity-100"
        aria-label={$t('memory.unlink')}
        disabled={busy}
        onclick={() => void write({ action: 'unlink', input: edge(m.id) })}
      >
        <LinkBreakIcon />
      </Button>
    </li>
  {:else}<li class="text-sm text-muted-foreground">{$t('memory.noLinks')}</li>{/each}
</ul>
