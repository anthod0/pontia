<script lang="ts">
  import * as Tabs from '$lib/components/ui/tabs'

  let { label, tabs, onPopover = false }: {
    label: string
    tabs: { value: string; label: string; count?: number }[]
    onPopover?: boolean
  } = $props()
  const segment = $derived(['h-full min-h-0! flex-none rounded-chip px-2.5 text-xs aria-selected:bg-card group-data-[variant=default]/tabs-list:aria-selected:shadow-sm',
    !onPopover && 'dark:aria-selected:bg-[#45403d]',
  ])
</script>

<Tabs.List aria-label={label} class="self-start rounded-action p-0.5 h-[30px] pointer-coarse:h-9">
  {#each tabs as tab (tab.value)}
    <Tabs.Trigger value={tab.value} class={segment}>
      {tab.label} {#if tab.count !== undefined}<span class="text-muted-foreground tabular-nums">{tab.count}</span>{/if}
    </Tabs.Trigger>
  {/each}
</Tabs.List>
