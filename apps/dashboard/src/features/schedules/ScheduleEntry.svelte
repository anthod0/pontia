<script lang="ts">
  import { page } from '$app/state'
  import Clock from 'phosphor-svelte/lib/ClockCountdownIcon'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { t } from '$lib/i18n'
  import { navigate, dashboardRelativePath } from '$lib/navigation'
  let { mobile = false, handle, deviceName }: { deviceName?:string; mobile?: boolean; handle?: string } = $props()
  const open = () => navigate('/schedules', undefined, { scope: handle ? '/' + handle : undefined })
</script>

{#if mobile}
  <h2 class="mb-2 text-sm font-medium text-muted-foreground">{$t('schedule.automation')}</h2>
  <button class="mobile-row mb-5 w-full rounded-panel border bg-card px-3" onclick={open}>
    <Clock />{$t('schedule.title')}<Caret class="ml-auto" />
  </button>
{:else}
  <Sidebar.MenuItem>
    <Sidebar.MenuButton
      class="h-9 px-3 text-13"
      tooltipContent={deviceName ? $t('devices.schedulesOf', {name:deviceName}) : $t('schedule.title')}
      isActive={dashboardRelativePath(page.url.pathname) === '/schedules'}
      onclick={open}
    >
      <Clock /><span>{$t('schedule.title')}</span>
    </Sidebar.MenuButton>
  </Sidebar.MenuItem>
{/if}
