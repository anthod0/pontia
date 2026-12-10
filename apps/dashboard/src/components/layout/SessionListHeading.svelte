<script lang="ts" module>
  export const headerButtonClass = 'inline-flex size-6 shrink-0 items-center justify-center rounded-full p-0 text-muted-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-hidden [&>svg]:size-[15px]'
</script>
<script lang="ts">
  import { t } from '$lib/i18n';
  import ArrowUpRightIcon from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import NotePencilIcon from 'phosphor-svelte/lib/NotePencilIcon'
  import * as Sidebar from '$lib/components/ui/sidebar/index.js'
  import * as Tooltip from '$lib/components/ui/tooltip/index.js'
  import ShortcutKeys from '$lib/components/shortcuts/ShortcutKeys.svelte'
  import { cn } from '$lib/utils.js'
  import type { Snippet } from 'svelte'
  let { sessionsOpen = $bindable(), onNewChat, onAll, picker, filter }: {
    sessionsOpen: boolean; onNewChat: () => void; onAll: () => void; picker?: Snippet<[boolean]>; filter: Snippet
  } = $props()
</script>
    <Sidebar.GroupLabel class="sticky top-0 z-10 flex h-8 items-center gap-1 bg-sidebar p-0 pr-0.5 pl-2">
      <button
        type="button"
        class="flex min-w-0 items-center gap-1 rounded-tooltip text-left font-medium hover:text-sidebar-accent-foreground focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-hidden"
        aria-expanded={sessionsOpen}
        onclick={() => (sessionsOpen = !sessionsOpen)}
      >
        <span>{$t('sessions.title')}</span>
        <CaretRightIcon class={cn('size-3 transition-transform', sessionsOpen && 'rotate-90')} />
      </button>
      <span class="flex-1"></span>
      <span class="flex items-center gap-0.5">
        {@render picker?.(false)}
        <Tooltip.Root>
          <Tooltip.Trigger>
            {#snippet child({ props })}
              <button {...props} type="button" class={headerButtonClass} aria-label={$t('nav.newChat')} onclick={onNewChat}>
                <NotePencilIcon />
              </button>
            {/snippet}
          </Tooltip.Trigger>
          <Tooltip.Content side="bottom">
            {$t('nav.newChat')}
            <ShortcutKeys shortcutId="newChat" aria-hidden="true" />
          </Tooltip.Content>
        </Tooltip.Root>
        <button
          type="button"
          class={headerButtonClass}
          aria-label={$t('sessions.openAll')}
          title={$t('sessions.all')}
          onclick={onAll}
        >
          <ArrowUpRightIcon />
        </button>
        {@render filter()}
      </span>
    </Sidebar.GroupLabel>
