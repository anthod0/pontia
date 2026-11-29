<script lang="ts">
  import { page } from '$app/state'
  import Clock from 'phosphor-svelte/lib/ClockCountdownIcon'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { t } from '$lib/i18n'
  import { navigate, dashboardRelativePath } from '$lib/navigation'
  import { scheduleList } from './queries'
  let { mobile = false, handle }: { mobile?: boolean; handle?: string } = $props()
  const schedules = scheduleList()
  const count = $derived(schedules.data?.filter((s) => s.enabled).length)
  const open = () => navigate('/schedules', undefined, { scope: handle ? '/' + handle : undefined })
</script>

{#if mobile}
  <h2 class="mb-2 text-sm font-medium text-muted-foreground">{$t('schedule.automation')}</h2>
  <button class="mobile-row mb-5 w-full rounded-panel border bg-card px-3" onclick={open}>
    <Clock />{$t('schedule.title')}
    <small class="ml-auto">
      {count === undefined ? '—' : $t('schedule.enabledCount', { n: count })}
    </small><Caret />
  </button>
{:else}
  <Sidebar.Group>
    <Sidebar.Menu>
      <Sidebar.MenuItem>
        <Sidebar.MenuButton
          tooltipContent={$t('schedule.title')}
          isActive={dashboardRelativePath(page.url.pathname) === '/schedules'}
          onclick={open}
        >
          <Clock /><span>{$t('schedule.title')}</span><span
            class="ml-auto text-xs tabular-nums text-muted-foreground"
          >
            {count ?? '—'}
          </span>
        </Sidebar.MenuButton>
      </Sidebar.MenuItem>
    </Sidebar.Menu>
  </Sidebar.Group>
{/if}
