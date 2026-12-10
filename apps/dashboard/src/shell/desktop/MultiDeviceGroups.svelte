<script lang="ts">
  import { page } from '$app/state'
  import { navigate } from '$lib/navigation'
  import { t } from '$lib/i18n'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { useDashboardHost } from '../../device/hostContext'
  import DeviceProvider from '../../device/DeviceProvider.svelte'
  import DeviceBotSection from './DeviceBotSection.svelte'
  import SessionDevicePicker from './SessionDevicePicker.svelte'
  import BotListHeading from '../../components/bots/BotListHeading.svelte'
  import BotSettingsDialog from '../../components/bots/BotSettingsDialog.svelte'
  import BotRouteTopicDialog from '../../components/bots/BotRouteTopicDialog.svelte'
  import DeviceSessionList from '../../components/layout/DeviceSessionList.svelte'
  import SessionFilter from '../../components/layout/SessionFilter.svelte'
  import SessionListHeading from '../../components/layout/SessionListHeading.svelte'
  import type { SidebarLayout } from './sidebarLayout.svelte'
  let {layout}: {layout: SidebarLayout} = $props()
  const host = useDashboardHost()
  const sidebar = Sidebar.useSidebar()
  const active = $derived(host.activeDevice)
  const target = $derived(layout.sessionDevice)
  let creating = $state(false)
  let topicBotId = $state<string>()
  const sessionsOpen = $derived(!layout.closedSessions[target?.handle ?? ''])
  function setSessionsOpen(open: boolean) { if (target) layout.closedSessions[target.handle] = !open }
  const go = (path: string) => navigate(path, undefined, {scope: '/' + target!.handle})
</script>
<div>
  <BotListHeading grouped activeBotId={page.params.botId} scope={host.routeScope} disabled={active?.state !== 'online'} oncreate={() => creating = true} oncreateTopic={id => topicBotId = id}/>
  {#each host.devices as device (device.handle)}<DeviceBotSection {device} bind:collapsedBot={layout.collapsedBots[device.handle]}/>{/each}
</div>
{#if active?.runtime}
  {#key active.runtime}<DeviceProvider device={active.runtime}>
    {#if creating}<BotSettingsDialog onclose={() => creating = false} onsaved={bot => {
      creating = false
      void navigate('/bots/' + encodeURIComponent(bot.bot_id), undefined, {scope: host.routeScope})
    }}/>{/if}
    <BotRouteTopicDialog bind:topicBotId scope={host.routeScope}/>
  </DeviceProvider>{/key}
{/if}
{#snippet picker(rail: boolean)}<SessionDevicePicker {layout} {rail}/>{/snippet}
{#snippet hint()}
  {#if active && target && active.handle !== target.handle}
    <div class="flex h-6 items-center justify-between gap-1 px-2 text-xs">
      <span class="truncate text-muted-foreground">{$t('devices.sessionsOf', {name:target.name})}</span>
      <button class="shrink-0 font-medium text-primary" aria-label={$t('devices.returnSessions', {name:active.name})} onclick={() => layout.selectSessions(active!.handle)}>{$t('devices.returnCurrent')}</button>
    </div>
  {/if}
{/snippet}
{#if target?.state === 'online' && target.runtime}
  {#key target.runtime}<DeviceProvider device={target.runtime}><DeviceSessionList bind:sessionsOpen={() => sessionsOpen, setSessionsOpen} handle={target.handle} {picker} {hint} onNewChat={() => go('/chat')}/></DeviceProvider>{/key}
{:else if target}
  <Sidebar.Group>
    {#if sidebar.state === 'collapsed'}{@render picker(true)}
    {:else}
      <SessionListHeading bind:sessionsOpen={() => sessionsOpen, setSessionsOpen} {picker} onAll={() => go('/sessions')} onNewChat={() => go('/chat')}>
        {#snippet filter()}
          {#if target.runtime}
            {#key target.runtime}<DeviceProvider device={target.runtime}><SessionFilter/></DeviceProvider>{/key}
          {/if}
        {/snippet}
      </SessionListHeading>
      {@render hint()}
      {#if sessionsOpen}
        {#if target.state === 'connecting'}<Sidebar.MenuSkeleton/><Sidebar.MenuSkeleton/>
        {:else}
          <div class="rounded-item border border-dashed p-2 text-xs text-muted-foreground">{$t('devices.reconnecting', {name:target.name})} · <button class="text-primary" onclick={() => host.retryDevice(target!.handle)}>{$t('common.retry')}</button></div>
        {/if}
      {/if}
    {/if}
  </Sidebar.Group>
{/if}
