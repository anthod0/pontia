<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Popover from '$lib/components/ui/popover'
  import LinkBreakIcon from 'phosphor-svelte/lib/LinkBreakIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import type { MemoryView, MemoryEdit } from '../../api/types'
  let {
    memory,
    all,
    related,
    workspaceName,
    write,
    busy,
    onpeek,
    jump,
  }: {
    memory: MemoryView
    all: MemoryView[]
    related: MemoryView[]
    workspaceName: (id: string | null) => string | null
    write: (edit: MemoryEdit) => Promise<boolean>
    busy: boolean
    onpeek: (id: string | null) => void
    jump: (id: string) => void
  } = $props()
  let picker = $state(false),
    search = $state('')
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
</script>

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
