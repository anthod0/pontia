<script lang="ts">
  import { onMount, tick } from 'svelte'
  import GraphIcon from 'phosphor-svelte/lib/GraphIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import { t } from '$lib/i18n'
  import type { WorkflowListItemView } from '../../api/types'
  import type { WorkflowReference } from './reference'

  let {
    references,
    details = [],
    pulse = null,
    disabled = false,
    mobile = false,
    onremove,
    onopen,
  }: {
    references: readonly WorkflowReference[]
    details?: readonly WorkflowListItemView[]
    pulse?: { workflowId: string; version: number } | null
    disabled?: boolean
    mobile?: boolean
    onremove: (workflowId: string) => void
    onopen?: (workflowId: string) => void
  } = $props()

  const detailById = $derived(new Map(details.map((item) => [item.workflow_id, item])))
  let row = $state<HTMLDivElement | null>(null)
  let fadesRight = $state(false)

  function updateOverflow(): void {
    if (!row || !mobile) return
    fadesRight = row.scrollLeft + row.clientWidth < row.scrollWidth - 1
  }

  onMount(() => {
    if (!row || !mobile) return
    const observer = new ResizeObserver(updateOverflow)
    observer.observe(row)
    updateOverflow()
    return () => observer.disconnect()
  })

  $effect(() => {
    if (!references.length) fadesRight = false
    else void tick().then(updateOverflow)
  })
</script>

<Tooltip.Provider>
  <div
    bind:this={row}
    class={[
      'flex min-w-0 gap-1.5',
      mobile ? 'workflow-reference-mobile-row mr-[-0.5rem] flex-nowrap overflow-x-auto pr-2' : 'flex-wrap',
      fadesRight && '[mask-image:linear-gradient(to_right,#000_calc(100%-28px),transparent)]',
    ]}
    onscroll={updateOverflow}
  >
    {#each references as reference (reference.workflow_id)}
      {@const detail = detailById.get(reference.workflow_id)}
      {@const title = detail?.title ?? reference.title}
      {@const pulsing = pulse?.workflowId === reference.workflow_id}
      {#key pulsing ? pulse.version : 0}
        <span
          class={[
            'workflow-reference-chip inline-flex max-w-full shrink-0 items-center rounded-chip bg-muted text-13 text-foreground transition-[background-color,box-shadow] dark:bg-foreground/[.08]',
            mobile ? 'h-8 max-w-60' : 'h-7 hover:bg-foreground/[.09] dark:hover:bg-foreground/[.13]',
            disabled && 'opacity-55',
            pulsing && 'workflow-reference-pulse',
          ]}
          role="group"
          aria-label={`${$t('workflows.title')}: ${title}`}
        >
          <Tooltip.Root>
            <Tooltip.Trigger
              class={[
                'workflow-reference-open inline-flex h-full min-w-0 items-center gap-1.5 rounded-l-chip pl-2.5 pr-0.5 outline-none',
                !mobile && 'pl-[9px]',
              ]}
              onclick={() => onopen?.(reference.workflow_id)}
            >
              <GraphIcon class="size-3.5 shrink-0 text-primary" />
              <span class={['truncate font-medium', mobile ? 'max-w-42' : 'max-w-60']}>{title}</span>
            </Tooltip.Trigger>
            {#if !mobile}
              <Tooltip.Content side="top" class="max-w-70 break-words">
                <span class="block font-medium">{title}</span>
                {#if detail}
                  <span class="block text-xs opacity-80">
                    {$t(`workflows.state.${detail.state}` as 'workflows.state.running')} ·
                    {detail.agent_completed_count}/{detail.agent_total_count} ·
                    <span class="font-mono">{reference.workflow_id}</span>
                  </span>
                {:else}
                  <span class="block font-mono text-xs opacity-80">{reference.workflow_id}</span>
                {/if}
                <span class="block text-xs opacity-80">{$t('workflows.reference.open')}</span>
              </Tooltip.Content>
            {/if}
          </Tooltip.Root>
          <button
            type="button"
            class={[
              'relative mx-1 ml-0.5 grid shrink-0 place-items-center rounded-full text-muted-foreground outline-none after:absolute after:-inset-1.5 hover:bg-foreground/[.08] hover:text-foreground focus-visible:ring-2 focus-visible:ring-primary disabled:pointer-events-none',
              mobile ? 'size-6 after:-inset-2.5' : 'size-5',
            ]}
            disabled={disabled}
            aria-label={$t('workflows.reference.remove', { title })}
            onclick={() => onremove(reference.workflow_id)}
          >
            <XIcon class={mobile ? 'size-[13px]' : 'size-3'} />
          </button>
        </span>
      {/key}
    {/each}
  </div>
</Tooltip.Provider>

<style>
  :global(.workflow-reference-pulse) {
    animation: workflow-reference-pulse 1.5s ease-out;
  }

  :global(.workflow-reference-chip:has(.workflow-reference-open:focus-visible)) {
    box-shadow: 0 0 0 2px var(--primary);
  }

  :global(.workflow-reference-mobile-row) {
    scrollbar-width: none;
  }

  :global(.workflow-reference-mobile-row::-webkit-scrollbar) {
    display: none;
  }

  @keyframes workflow-reference-pulse {
    0%, 70% { box-shadow: 0 0 0 2px color-mix(in srgb, var(--primary) 50%, transparent); }
    100% { box-shadow: 0 0 0 2px transparent; }
  }
</style>
