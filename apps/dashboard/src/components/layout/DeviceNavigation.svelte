<script lang="ts">
  import { page } from '$app/state'
  import SquaresFour from 'phosphor-svelte/lib/SquaresFourIcon'
  import ArrowsClockwise from 'phosphor-svelte/lib/ArrowsClockwiseIcon'
  import Lightning from 'phosphor-svelte/lib/LightningIcon'
  import Clock from 'phosphor-svelte/lib/ClockCountdownIcon'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { t } from '$lib/i18n'
  import { navigate, dashboardRelativePath } from '$lib/navigation'

  let { mobile = false, handle }: { mobile?: boolean; handle?: string } = $props()
  const automation = [
    { path: '/schedules', label: 'schedule.title', icon: Clock },
    { path: '/triggers', label: 'trigger.title', icon: Lightning },
  ] as const
  const path = $derived(dashboardRelativePath(page.url.pathname))
  const active = (route: string) => path === route || path.startsWith(route + '/')
  const open = (route: string) => navigate(route, undefined, { scope: handle ? '/' + handle : undefined })
</script>

{#if mobile}
  <h2 class="mb-2 text-sm font-medium text-muted-foreground">{$t('nav.apps')}</h2>
  <button class="mobile-row mb-5 w-full rounded-panel border bg-card px-3" onclick={() => open('/apps')}>
    <SquaresFour />{$t('mcp.title')}<Caret class="ml-auto text-muted-foreground" />
  </button>
  <h2 class="mb-2 text-sm font-medium text-muted-foreground">{$t('schedule.automation')}</h2>
  <div class="mb-5 divide-y rounded-panel border bg-card px-3">
    {#each automation as item (item.path)}
      <button class="mobile-row" onclick={() => open(item.path)}>
        <item.icon />{$t(item.label)}<Caret class="ml-auto text-muted-foreground" />
      </button>
    {/each}
  </div>
{:else}
  <Sidebar.MenuItem>
    <Sidebar.MenuButton class="h-9 text-13" isActive={active('/apps')} tooltipContent={$t('nav.apps')} onclick={() => open('/apps')}>
      <SquaresFour /><span>{$t('nav.apps')}</span>
    </Sidebar.MenuButton>
  </Sidebar.MenuItem>
  <Sidebar.MenuItem>
    <DropdownMenu.Root>
      <DropdownMenu.Trigger>
        {#snippet child({ props })}
          <Sidebar.MenuButton {...props} class="h-9 text-13 aria-expanded:bg-sidebar-accent aria-expanded:font-medium aria-expanded:text-sidebar-accent-foreground" isActive={automation.some(item => active(item.path))} tooltipContent={$t('schedule.automation')}>
            <ArrowsClockwise /><span>{$t('schedule.automation')}</span>
          </Sidebar.MenuButton>
        {/snippet}
      </DropdownMenu.Trigger>
      <DropdownMenu.Content side="right" sideOffset={14} align="start" alignOffset={-5} class="flex w-46 flex-col gap-0.5 shadow-lg">
        {#each automation as item (item.path)}
          <DropdownMenu.Item class="h-9 gap-2 px-2.5 text-13 aria-[current=page]:font-medium" aria-current={active(item.path) ? 'page' : undefined} onSelect={() => open(item.path)}>
            <item.icon />{$t(item.label)}
          </DropdownMenu.Item>
        {/each}
      </DropdownMenu.Content>
    </DropdownMenu.Root>
  </Sidebar.MenuItem>
{/if}
