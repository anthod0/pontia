<script lang="ts">
  import { mergeProps } from 'bits-ui'
  import type FileTextIcon from 'phosphor-svelte/lib/FileTextIcon'
  import { Badge } from '$lib/components/ui/badge'
  import * as Tabs from '$lib/components/ui/tabs'
  import * as Tooltip from '$lib/components/ui/tooltip'

  let { value, icon: Icon, label, count = 0, detail, ref = $bindable(null), onclick, onbadgeclick }: {
    value: string
    icon: typeof FileTextIcon
    label: string
    count?: number
    detail?: string
    ref?: HTMLButtonElement | null
    onbadgeclick?: () => void
    onclick?: () => void
  } = $props()
  const description = $derived(count > 0 ? `${label} · ${detail}` : label)
</script>

<Tooltip.Root>
  <Tooltip.Trigger>
    {#snippet child({ props })}
      <Tabs.Trigger {...mergeProps(props, { onclick: (event: MouseEvent) => {
          if (onbadgeclick && event.target instanceof Element && event.target.closest('[data-slot=badge]')) onbadgeclick()
          else onclick?.()
        } })} bind:ref {value} aria-label={description}
        class="h-full min-w-7 max-w-9 flex-1 px-0 group-data-[orientation=horizontal]/tabs:after:bottom-0">
        <Icon />
        {#if count > 0}
          <Badge class="absolute top-1.5 left-[calc(50%+4px)] h-4 min-w-4 rounded-chip px-1 text-10 text-white tabular-nums ring-2 ring-surface">{count > 99 ? '99+' : count}</Badge>
        {/if}
      </Tabs.Trigger>
    {/snippet}
  </Tooltip.Trigger>
  <Tooltip.Content side="bottom">{description}</Tooltip.Content>
</Tooltip.Root>
