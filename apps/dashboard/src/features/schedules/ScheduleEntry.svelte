<script lang="ts">
  import { page } from '$app/state'
  import AutomationCounts from '../triggers/AutomationCounts.svelte'
  import Lightning from 'phosphor-svelte/lib/LightningIcon'
  import Clock from 'phosphor-svelte/lib/ClockCountdownIcon'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { t } from '$lib/i18n'
  import { navigate, dashboardRelativePath } from '$lib/navigation'
  let {
    runtime,
    mobile = false,
    handle,
    deviceName,
  }: {
    runtime?: import('../../device/runtime').DeviceRuntime | null
    deviceName?: string
    mobile?: boolean
    handle?: string
  } = $props()
  const sidebar = Sidebar.useSidebar()
  const open = (path: string) => navigate(path, undefined, { scope: handle ? '/' + handle : undefined })
</script>

{#snippet entries()}
  {#each ['schedules', 'triggers'] as item}
    {@const schedule = item === 'schedules'}
    {@const Icon = schedule ? Clock : Lightning}
    {@const title = $t(schedule ? 'schedule.title' : 'trigger.title')}
    {#if mobile}
      <button class="mobile-row w-full px-3" onclick={() => open('/' + item)}>
        <Icon />{title}
        {#if runtime}{#key runtime}<AutomationCounts device={runtime} {mobile} {schedule} />{/key}{/if}
        <Caret />
      </button>
    {:else}
      <Sidebar.MenuItem>
        <Sidebar.MenuButton
          class="size-8"
          aria-label={title}
          tooltipContentProps={{ hidden: false, side: sidebar.open ? 'top' : 'right' }}
          tooltipContent={deviceName
            ? $t(schedule ? 'devices.schedulesOf' : 'trigger.of', { name: deviceName })
            : title}
          isActive={dashboardRelativePath(page.url.pathname).split('/')[1] === item}
          onclick={() => open('/' + item)}
        >
          <Icon />
        </Sidebar.MenuButton>
      </Sidebar.MenuItem>
    {/if}
  {/each}
{/snippet}

{#if mobile}
  <h2 class="mb-2 text-sm font-medium text-muted-foreground">{$t('schedule.automation')}</h2>
  <div class="mb-5 divide-y rounded-panel border bg-card">{@render entries()}</div>
{:else}
  {@render entries()}
{/if}
