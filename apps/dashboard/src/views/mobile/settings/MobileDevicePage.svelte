<script lang="ts">
  import { countBadge, errorAlert } from '../../../features/cowork/CoworkPresentation.svelte'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import { tryUseCowork } from '../../../features/cowork/context'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import ScheduleEntry from '../../../features/schedules/ScheduleEntry.svelte'
  import AboutLinks from '../../../components/settings/AboutLinks.svelte'
  import TagIcon from 'phosphor-svelte/lib/TagIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon'
  import DownloadIcon from 'phosphor-svelte/lib/DownloadSimpleIcon'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { downloads } from '$lib/downloads/manager'
  import { useMobileHeader } from '../../../shell/mobile/header'
  import MobileDownloadsSheet from './MobileDownloadsSheet.svelte'
  import { useDashboardHost } from '../../../device/hostContext'
  import { settingsSections } from '../../../components/settings/sections'
  import { deviceStateLabel } from '../../../components/devices/deviceState'
  const { switchDevice } = useMobileHeader()
  const activeCount = $derived($downloads.filter((task) => task.status === 'receiving').length)
  const cowork = tryUseCowork()
  const stack = useMobileStack()
  const host = useDashboardHost()
  const update = $derived(host.activeDevice?.update)
  let downloadsOpen = $state(false)
  $effect(() => {
    if (!$downloads.length) downloadsOpen = false
  })
</script>

<div class="my-3 flex items-center gap-4 rounded-panel border bg-card p-4">
  <DesktopIcon class="size-8 shrink-0 text-primary" />
  <div class="min-w-0">
    <p class="truncate font-semibold">{host.activeDevice?.name}</p>
    <small>{$t(deviceStateLabel[host.activeDevice?.state ?? 'offline'])}</small>
  </div>
  {#if host.canSwitchDevice}<button
      class="ml-auto min-h-11 rounded-chip bg-muted px-4"
      onclick={switchDevice}>{$t('devices.switch')}</button
    >{/if}
</div>
{#if host.activeDevice?.runtime}<ScheduleEntry runtime={host.activeDevice.runtime} mobile />{/if}
{#snippet teamScreen()}
  {#await import('../../../features/cowork/mobile/MobileTeamScreen.svelte') then module}
    <module.default />
  {:catch error}{@render errorAlert(String(error))}{/await}
{/snippet}
{#if cowork?.enabled}
  <h2 class="mb-2 text-sm font-medium text-muted-foreground">Collaboration</h2>
  <button class="mobile-row mb-5 w-full rounded-panel border bg-card px-3" onclick={() => stack?.open({ content: teamScreen, backLabel: 'Back' })}>
    <UsersThreeIcon />
    <span class="flex-1 text-left">
      <strong class="block">Team</strong>
      {#if cowork.summary.ready}<small class="text-muted-foreground">{cowork.summary.hasTeams ? `${cowork.summary.totalPendingCount} pending · ${cowork.summary.totalUnreadAttentionCount} ${cowork.summary.totalUnreadAttentionCount === 1 ? 'notification' : 'notifications'}` : 'Create or join a team'}</small>{/if}
    </span>
    {#if cowork.summary.totalPendingCount}{@render countBadge(cowork.summary.totalPendingCount, true)}
    {:else if cowork.summary.totalUnreadAttentionCount}<span class="size-[7px] rounded-chip bg-primary"></span>{/if}
    <CaretRightIcon />
  </button>
{/if}
<h2 class="mb-2 text-sm font-medium text-muted-foreground">{$t('settings.title')}</h2>
<nav class="divide-y overflow-hidden rounded-panel border bg-card px-3" aria-label={$t('settings.sections')}>
  {#each settingsSections.filter(section => !section.desktopOnly) as section (section.path)}
    <button class="mobile-row" onclick={() => navigate(section.path)}
      ><section.icon />{$t(section.label)}<CaretRightIcon class="ml-auto text-muted-foreground" /></button
    >
  {/each}
</nav>
{#if $downloads.length}<button
    class="mobile-row mt-4 rounded-panel border bg-card px-3"
    onclick={() => (downloadsOpen = true)}
    ><DownloadIcon />{$t('downloads.title')}{#if activeCount}<small
        >{$t('downloads.activeCount', { count: activeCount })}</small
      >{/if}<CaretRightIcon class="ml-auto" /></button
  >{/if}

<section class="mt-5 space-y-3" aria-labelledby="mobile-about-title">
  <h2 id="mobile-about-title" class="text-sm font-medium text-muted-foreground">{$t('about.title')}</h2>
  <AboutLinks version={update?.version}>
    {#snippet firstRow()}
      <div class="mobile-row">
        <TagIcon class="shrink-0 text-muted-foreground" />
        <dl class="flex min-w-0 items-center gap-3">
          <div class="flex min-w-0 items-baseline gap-1">
            <dt>Dashboard</dt>
            <dd class="truncate text-sm tabular-nums text-muted-foreground" title={import.meta.env.VITE_PONTIA_VERSION}>{import.meta.env.VITE_PONTIA_VERSION}</dd>
          </div>
          {#if host.mode === 'public'}
            <div class="flex min-w-0 items-baseline gap-1">
              <dt>pontiad</dt>
              <dd class="truncate text-sm tabular-nums text-muted-foreground" title={update?.version ?? undefined}>{update?.version || '—'}</dd>
            </div>
          {/if}
        </dl>
        {#if update?.pendingTarget}
          <span role="status" class="ml-auto shrink-0 text-primary">
            <CircleNotchIcon class="size-4 animate-spin" />
            <span class="sr-only">{$t('about.updating', { target: update.pendingTarget })}</span>
          </span>
        {:else if update?.canUpdate}
          <button class="ml-auto min-h-11 min-w-11 shrink-0 text-end text-sm font-medium text-primary" onclick={() => { if (update) update.confirming = true }}>{$t('version.install')}</button>
        {/if}
      </div>
    {/snippet}
  </AboutLinks>
</section>

<MobileDownloadsSheet bind:open={downloadsOpen} />
