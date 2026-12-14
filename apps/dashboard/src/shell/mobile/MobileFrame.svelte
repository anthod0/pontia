<script lang="ts">
  import { tryUseCowork } from '../../features/cowork/context'
  import { provideMobileHeader } from './header'
  import { untrack, type Snippet } from 'svelte'
  import { page } from '$app/state'
  import { afterNavigate } from '$app/navigation'
  import { readable } from 'svelte/store'
  import { sessionChatTitle } from '$lib/session-chat/sessionChat'
  import { t } from '$lib/i18n'
  import { dashboardRelativePath, navigate } from '$lib/navigation'
  import { keyboardOpen } from '$lib/visualViewport'
  import { chromeMetrics } from '$lib/mobile/chromeMetrics'
  import { chatSwipe, edgeSwipeBack } from '$lib/mobile/gestures'
  import { provideMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { createBotDirectory } from '../../features/bots/botDirectory.svelte'
  import { provideMobileDirectory } from '../../features/bots/mobileDirectory'
  import { isSettingsSectionActive, settingsSections } from '../../components/settings/sections'
  import type { DeviceRuntime } from '../../device/runtime'
  import { useDashboardHost } from '../../device/hostContext'
  import MobileDeviceSheet from './MobileDeviceSheet.svelte'
  import MobileHeader from './MobileHeader.svelte'
  import MobileOverlayHost from './MobileOverlayHost.svelte'
  import MobileTabBar from './MobileTabBar.svelte'
  import MobileBotTitlePlaceholder from '../../views/mobile/bots/MobileBotTitlePlaceholder.svelte'
  import { tabs, parentTab } from './tabs'

  let { device, children }: { device?: DeviceRuntime; children: Snippet } = $props()
  const cowork = tryUseCowork()
  const host = useDashboardHost()
  const directory = provideMobileDirectory(untrack(() => device ? createBotDirectory(device, () => path === '/bots') : null))
  const stack = provideMobileStack()
  const sessionDetail = $derived(device?.sessions.sessionDetail ?? readable(null))
  const sessionTitle = $derived($sessionDetail && $sessionDetail.session.session_id === page.params.sessionId ? sessionChatTitle($sessionDetail.session,$t) : undefined)
  const { title: heading, action } = provideMobileHeader(() => switchOpen = true)
  let scroller: HTMLElement
  let scrolled = $state(false)
  let switchOpen = $state(false)
  const path = $derived(dashboardRelativePath(page.url.pathname))
  const chat = $derived(!!page.params.botId || !!page.params.sessionId)
  const newChat = $derived(path === '/chat' || path === '/new')
  const tab = $derived(tabs.find(tab => tab.path === path))
  const hasTabs = $derived(!!tab && !$keyboardOpen && !stack.layers.length)
  const section = $derived(settingsSections.find(section => isSettingsSectionActive(section, path)))
  const bot = $derived(directory?.bots?.find(bot => bot.bot_id === page.params.botId))
  // The entry page usually reopens a Bot chat, so while loading it and a Bot chat hold the Bot title's place.
  const titlePending = $derived(((path === '/' && !directory?.bots) || (page.params.botId !== undefined && !bot))
    && host.activeDevice?.state !== 'offline' && !host.loadError && !host.onboarding)
  const title = $derived(bot?.name ?? sessionTitle ?? $t(tab?.label ?? section?.label ?? (path === '/schedules' ? 'schedule.title' : newChat ? 'nav.newChat' : path.startsWith('/chat/') ? 'sessions.title' : 'mobile.chats')))
  $effect(() => {
    if (chat && !stack.layers.length && !switchOpen) {
      return chatSwipe(scroller, $keyboardOpen ? undefined : back)
    }
  })
  afterNavigate(() => {
    scroller?.scrollTo({top: 0})
  })
  function back() {
    if (stack.layers.length) stack.back()
    else if (path.startsWith('/bots/') && page.url.searchParams.has('topic')) {
      void navigate(path, undefined, {replaceState:true})
    } else if (page.state.mobileBack && !path.startsWith('/bots/')) history.back()
    else {
      const parent = parentTab(path)
      void navigate(parent, parent === '/bots' ? { view: 'list' } : undefined, {scope: host.routeScope, replaceState: true})
    }
  }
  $effect(() => {
    const id = page.state.mobileLayer
    untrack(() => stack.reconcile(id))
  })
</script>

{#snippet pendingTitle()}<MobileBotTitlePlaceholder />{/snippet}

<div class="mobile-shell" data-tabs={hasTabs} data-keyboard={$keyboardOpen}>
  <div inert={stack.layers.some(layer => layer.content)} class="relative isolate flex h-full flex-col" use:edgeSwipeBack={!chat && !tab && !newChat && !stack.layers.length ? back : undefined}>
    <div class="mobile-chrome" data-scrolled={scrolled} use:chromeMetrics={'--mobile-header-h'}>
      <MobileHeader customTitle={$heading ?? (titlePending ? pendingTitle : null)} {title} device={tab ? host.activeDevice : null} back={tab ? undefined : back}
        modal={newChat}
        switchDevice={tab && host.canSwitchDevice ? () => switchOpen = true : undefined} action={$action} />
    </div>
    <main bind:this={scroller} onscroll={() => scrolled = scroller.scrollTop > 0} class="mobile-body" class:mobile-root={!!tab}>{@render children()}</main>
    {#if hasTabs}
      <MobileTabBar hasPendingTeamMessages={!!cowork?.enabled && cowork.summary.totalPendingCount > 0} {path} scope={host.routeScope} hasOpenTodos={directory?.hasOpenTodos ?? false}
        scrollTop={() => scroller.scrollTo({top: 0, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth'})} />
    {/if}
  </div>
  <MobileOverlayHost {stack} />
  {#if host.canSwitchDevice}<MobileDeviceSheet bind:open={switchOpen} />{/if}
</div>
