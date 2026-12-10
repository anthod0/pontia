<script lang="ts">
  import type { Snippet } from 'svelte'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import * as Collapsible from '$lib/components/ui/collapsible'
  import { t } from '$lib/i18n'
  let { count, expanded = $bindable(false), children }: { count: number; expanded?: boolean; children: Snippet } = $props()
</script>

<Collapsible.Root bind:open={expanded} class="mt-3 border-t pt-2">
  <Collapsible.Trigger class="flex w-full items-center gap-1 rounded-item py-2 text-left text-xs font-medium text-muted-foreground hover:bg-muted">
    <CaretRightIcon class={expanded ? 'rotate-90' : undefined} /> {$t('bots.resolved')} {count}
  </Collapsible.Trigger>
  <Collapsible.Content>
    {@render children()}
  </Collapsible.Content>
</Collapsible.Root>
