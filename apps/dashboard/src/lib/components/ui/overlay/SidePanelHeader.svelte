<script lang="ts">
  import type { Snippet } from 'svelte'
  import * as Tabs from '$lib/components/ui/tabs'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import { t } from '$lib/i18n'

  let { children, actions }: { children: Snippet; actions: Snippet } = $props()
</script>

<Tooltip.Provider>
  <header class="flex h-12 shrink-0 items-center gap-1 border-b px-2">
    <Tabs.List variant="line" aria-label={$t('nav.sidebar')} class="h-full min-w-0 flex-1 justify-start gap-0 overflow-x-auto px-0 pr-2 [scrollbar-width:none]">
      {@render children()}
    </Tabs.List>
    <div class="flex shrink-0 items-center gap-1">{@render actions()}</div>
  </header>
</Tooltip.Provider>
