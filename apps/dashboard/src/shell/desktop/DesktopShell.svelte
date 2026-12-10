<script lang="ts">
  import { tryUseCowork } from '../../features/cowork/context'
  import TeamEntry from '../../features/cowork/TeamEntry.svelte'
  import type { Snippet } from 'svelte'
  import { useDashboardHost } from '../../device/hostContext'
  import DeviceProvider from '../../device/DeviceProvider.svelte'
  import DesktopFrame from './DesktopFrame.svelte'
  import DeviceSessionList from '../../components/layout/DeviceSessionList.svelte';
  import SidebarDeviceSwitcher from './SidebarDeviceSwitcher.svelte';
  import AppSidebar from '../../components/layout/AppSidebar.svelte';
  import BotTopicColumn from '../../components/bots/BotTopicColumn.svelte'
  import DeviceBotList from '../../components/bots/DeviceBotList.svelte';
  import TopBar from '../../components/layout/TopBar.svelte';
  import ChatShortcuts from '../../components/chat/ChatShortcuts.svelte';
  import * as Sidebar from '$lib/components/ui/sidebar/index.js';
  import ShortcutManager from '$lib/components/shortcuts/ShortcutManager.svelte'
  import ShortcutHelp from '$lib/components/shortcuts/ShortcutHelp.svelte'
  import { registerShortcut } from '$lib/shortcuts/dispatch'
  import { SidebarLayout } from './sidebarLayout.svelte'
  import MultiDeviceGroups from './MultiDeviceGroups.svelte'
  import { toast } from 'svelte-sonner'
  import { t } from '$lib/i18n'
  let { children }: { children: Snippet } = $props()
  const cowork = tryUseCowork()
  const host = useDashboardHost()
  const layout = new SidebarLayout(host)
  if (host.mode === 'public') registerShortcut('previousDevice', event => {
    if (!event.repeat && host.previousDevice) {
      const previous = host.previousDevice
      host.selectDevice(previous.handle)
      toast.success($t('mobile.switched', {name: previous.name}))
    }
  })
  const active = $derived(host.activeDevice)
  const device = $derived(active?.runtime ?? null)
</script>

<ShortcutManager />
<ShortcutHelp scope={host.routeScope} />
<DesktopFrame>
  {#snippet sidebar()}
    {#if host.mode === 'local'}
      <ChatShortcuts />
      <AppSidebar onNewChat={host.openNewChat} onSettings={host.openSettings} />
    {:else}
      <AppSidebar onNewChat={host.openNewChat}
        multi={layout.multi} deviceName={layout.multi ? active?.name : undefined} settingsDisabled={!host.routeScope} settingsScope={host.routeScope}
        onSettings={host.openSettings} showSchedule={Boolean(active?.runtime)} scheduleHandle={active?.handle}>
        {#snippet teamEntry()}{#if cowork?.enabled}<TeamEntry />{/if}{/snippet}
        {#snippet deviceSwitcher(settings)}
          {#if host.canSwitchDevice}
            <SidebarDeviceSwitcher devices={host.devices} selected={active} previous={host.previousDevice} onAll={() => layout.select(null)} modes={!settings} multi={!settings && layout.multi} onSelect={settings ? host.selectDevice : value => layout.select(value)} />
          {/if}
        {/snippet}
        {#snippet groups()}
          {#if layout.multi}<MultiDeviceGroups {layout}/>
          {:else if active?.runtime}
            {#key active.runtime}
              <DeviceProvider device={active.runtime}>
                <DeviceBotList bind:collapsedBot={layout.collapsedBots[active.handle]} handle={active.handle} />
                <DeviceSessionList bind:sessionsOpen={() => !layout.closedSessions[active!.handle], open => layout.closedSessions[active!.handle] = !open} handle={active.handle} onNewChat={host.openNewChat} />
              </DeviceProvider>
            {/key}
          {:else if host.loadingDevices || !host.listConfirmed}
            <Sidebar.Group class="group-data-[collapsible=icon]:hidden">
              <Sidebar.GroupContent>
                <Sidebar.MenuSkeleton />
                <Sidebar.MenuSkeleton />
                <Sidebar.MenuSkeleton />
              </Sidebar.GroupContent>
            </Sidebar.Group>
          {/if}
        {/snippet}
      </AppSidebar>
      {#if device}
        {#key device}<DeviceProvider {device}><ChatShortcuts newChatHandle={active?.handle} /></DeviceProvider>{/key}
      {/if}
    {/if}
  {/snippet}
  {#snippet topicColumn()}
    {#if host.mode === 'local'}
      <BotTopicColumn />
    {:else if layout.multi}
      <BotTopicColumn devices={host.devices} handle={active?.handle}/>
    {:else if active?.runtime}
      {#key active.runtime}<DeviceProvider device={active.runtime}><BotTopicColumn handle={active.handle}/></DeviceProvider>{/key}
    {/if}
  {/snippet}
  {#snippet topbar()}
    {#if host.mode === 'local'}
      <TopBar />
    {:else if device}
      {#key device}<DeviceProvider {device}><TopBar deviceName={layout.multi ? active?.name : undefined}/></DeviceProvider>{/key}
    {:else}
      <header class="h-12"></header>
    {/if}
  {/snippet}
  {#snippet children()}{@render children()}{/snippet}
</DesktopFrame>
