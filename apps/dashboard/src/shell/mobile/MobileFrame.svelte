<script lang="ts">
  import { provideMobileHeader } from './header'
  import { untrack, type Snippet } from 'svelte'
  import { page } from '$app/state'
  import { afterNavigate } from '$app/navigation'
  import { PersistedState } from '$lib/storage'
  import { readable } from 'svelte/store'
  import { sessionChatTitle } from '$lib/session-chat/sessionChat'
  import { t } from '$lib/i18n'
  import { dashboardRelativePath, dashboardScope, navigate } from '$lib/navigation'
  import { keyboardOpen } from '$lib/visualViewport'
  import { chromeMetrics } from '$lib/mobile/chromeMetrics'
  import { chatListSwipe, chatSwipe, closeChatList, edgeSwipeBack } from '$lib/mobile/gestures'
  import { provideMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { createBotDirectory } from '../../features/bots/botDirectory.svelte'
  import { provideMobileDirectory } from '../../features/bots/mobileDirectory'
  import type { DeviceRuntime } from '../../device/runtime'
  import { useDashboardHost } from '../../device/hostContext'
  import MobileDeviceSheet from './MobileDeviceSheet.svelte'
  import MobileHeader from './MobileHeader.svelte'
  import MobileOverlayHost from './MobileOverlayHost.svelte'
  import MobileTabBar from './MobileTabBar.svelte'
  import MobileSessionsPage from '../../views/mobile/sessions/MobileSessionsPage.svelte'
  import MobileBotsPage from '../../views/mobile/MobileBotsPage.svelte'
  import MobileBotTitlePlaceholder from '../../views/mobile/bots/MobileBotTitlePlaceholder.svelte'
  import { mobilePage, parentTab } from './tabs'

  let { device, children }: { device?: DeviceRuntime; children: Snippet } = $props()
  const host = useDashboardHost()
  const directory = provideMobileDirectory(untrack(() => device ? createBotDirectory(device, () => path === '/bots' || botChat) : null))
  const stack = provideMobileStack()
  const sessionDetail = $derived(device?.sessions.sessionDetail ?? readable(null))
  const sessionTitle = $derived($sessionDetail && $sessionDetail.session.session_id === page.params.sessionId ? sessionChatTitle($sessionDetail.session,$t) : undefined)
  const { title: heading, action } = provideMobileHeader(() => switchOpen = true)
  let list = $state<HTMLElement>()
  let shade = $state<HTMLElement>()
  let bots = $state<ReturnType<typeof MobileBotsPage>>()
  let listScroller = $state<HTMLElement>()
  let returnSession = $state<string>()
  let fromSessions = $state(false)
  let returnTarget = $state<{ scope: string; botId: string }>()
  let listScrolled = $state(false)
  let listHeaderHeight = $state(64)
  let scroller = $state<HTMLElement>()
  let scrolled = $state(false)
  let switchOpen = $state(false)
  const preference = new PersistedState('pontia.mobileAllDevices', false, {
    parse: value => value === 'true',
    stringify: String,
  })
  const allDevices = $derived(host.canSwitchDevice && preference.current)
  const path = $derived(dashboardRelativePath(page.url.pathname))
  const managing = $derived(path.endsWith('/manage'))
  let fromDetails = $state(false)
  const botChat = $derived(!managing && !!page.params.botId && path.startsWith('/bots/'))
  const topic = $derived(path.startsWith('/bots/') && page.url.searchParams.has('topic'))
  const showBots = $derived(!!directory && path === '/bots' && page.url.searchParams.get('view') === 'list')
  const showSessions = $derived(!!device && path === '/sessions')
  const showList = $derived(showBots || showSessions)
  const sessionList = $derived(showSessions || (!!device && !!page.params.sessionId))
  const covered = $derived(stack.layers.some(layer => layer.content))
  const chat = $derived(botChat || !!page.params.sessionId)
  const { tab, newChat, triggerForm, title: pageTitle } = $derived(mobilePage(path, page.url.searchParams))
  const hasTabs = $derived(!!tab && !$keyboardOpen && !stack.layers.length)
  const bot = $derived(directory?.bots?.find(bot => bot.bot_id === page.params.botId))
  // The entry page usually reopens a Bot chat, so while loading it and a Bot chat hold the Bot title's place.
  const titlePending = $derived(((path === '/' && !directory?.bots) || (botChat && !bot))
    && host.activeDevice?.state !== 'offline' && !host.loadError && !host.onboarding)
  const title = $derived(managing ? $t('bots.settings') : bot?.name ?? sessionTitle ?? $t(pageTitle))
  $effect(() => {
    if (chat && scroller && !stack.layers.length && !switchOpen) {
      const returnsToList = botChat ? !topic : fromSessions || !page.state.mobileBack
      const layers = returnsToList && list && shade ? { list, shade } : undefined
      return chatSwipe(scroller, $keyboardOpen ? undefined : back, layers)
    }
  })
  $effect(() => {
    if (!showList || !listScroller || $keyboardOpen || stack.layers.length || switchOpen) return
    if (showSessions) {
      const id = returnSession
      if (id) return chatListSwipe(listScroller, () => void navigate('/chat/' + encodeURIComponent(id)))
      return
    }
    const target = returnTarget
    if (!target || target.scope !== dashboardScope(page.url.pathname)) return
    if (!directory?.bots?.some(bot => bot.bot_id === target.botId)) return
    return chatListSwipe(listScroller, () => {
      void navigate('/bots/' + encodeURIComponent(target.botId), undefined, { scope: target.scope, replaceState: true })
    })
  })
  afterNavigate(({ from }) => {
    fromDetails = botChat && from?.url.pathname === page.url.pathname + '/manage'
    fromSessions = !!from && dashboardRelativePath(from.url.pathname) === '/sessions'
    returnSession = showSessions && from && dashboardScope(from.url.pathname) === dashboardScope(page.url.pathname) ? from.params?.sessionId : undefined
    returnTarget = showBots && from?.params?.botId && !from.url.pathname.endsWith('/manage') && dashboardRelativePath(from.url.pathname).startsWith('/bots/') && !from.url.searchParams.has('topic')
      ? { scope: dashboardScope(from.url.pathname), botId: from.params.botId }
      : undefined
    const fromBots = from && dashboardRelativePath(from.url.pathname) === '/bots' && from.url.searchParams.get('view') === 'list'
    if (list && shade && ((botChat && fromBots) || (page.params.sessionId && fromSessions))) {
      closeChatList({ list, shade })
    }
    scroller?.scrollTo({top: 0})
  })
  function back() {
    if (stack.layers.length) stack.back()
    else if (fromDetails) history.back()
    else if (managing) void navigate('/bots')
    else if (triggerForm) void navigate('/triggers', { id: page.url.searchParams.get('id') }, {replaceState:true})
    else if (path === '/triggers' && page.url.searchParams.has('id')) void navigate('/triggers',undefined,{replaceState:true})
    else if (topic) {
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

{#snippet tabBar(current: string, body: HTMLElement | undefined)}
  <MobileTabBar path={current} scope={host.routeScope} hasOpenTodos={directory?.hasOpenTodos ?? false}
    scrollTop={() => body?.scrollTo({top: 0, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth'})} />
{/snippet}

<div class="mobile-shell" data-tabs={hasTabs} data-keyboard={$keyboardOpen}>
  {#if sessionList || (directory && (showBots || botChat))}
    <div bind:this={list} inert={!showList || covered} class="absolute inset-0 z-10 isolate flex flex-col bg-surface" class:-translate-x-full={!showList}
      style:--mobile-header-h={listHeaderHeight + 'px'} style:--mobile-footer-h="var(--mobile-tab-h)">
      <div class="mobile-chrome" data-scrolled={listScrolled} bind:clientHeight={listHeaderHeight}>
        <MobileHeader title={$t(sessionList ? 'sessions.title' : 'mobile.chats')} device={host.activeDevice} allDevices={!sessionList && allDevices} action={bots?.createAction}
          switchDevice={host.canSwitchDevice ? () => switchOpen = true : undefined} />
      </div>
      <main bind:this={listScroller} onscroll={event => listScrolled = event.currentTarget.scrollTop > 0} class="mobile-body mobile-root">
        {#if sessionList}
          <MobileSessionsPage />
        {:else}
          <MobileBotsPage bind:this={bots} active={showBots} {allDevices} />
        {/if}
      </main>
      {#if !showList || hasTabs}
        {@render tabBar(sessionList ? '/sessions' : '/bots', listScroller)}
      {/if}
    </div>
  {/if}
  <div inert={showList || covered} hidden={showList} class="relative isolate flex h-full flex-col bg-surface" use:edgeSwipeBack={!chat && !tab && !newChat && !stack.layers.length ? back : undefined}>
    <div class="mobile-chrome" data-scrolled={scrolled} use:chromeMetrics={'--mobile-header-h'}>
      <MobileHeader customTitle={$heading ?? (titlePending ? pendingTitle : null)} {title} device={tab ? host.activeDevice : null} back={tab ? undefined : back}
        modal={newChat || triggerForm}
        switchDevice={tab && host.canSwitchDevice ? () => switchOpen = true : undefined} action={$action} />
    </div>
    <main bind:this={scroller} onscroll={event => scrolled = event.currentTarget.scrollTop > 0} class="mobile-body" class:mobile-root={!!tab}>{@render children()}</main>
    {#if chat}
      <div bind:this={shade} class="pointer-events-none absolute inset-0 z-10 bg-black opacity-0"></div>
    {/if}
    {#if hasTabs && !showList}
      {@render tabBar(path, scroller)}
    {/if}
  </div>
  <MobileOverlayHost {stack} />
  {#if host.canSwitchDevice}<MobileDeviceSheet bind:open={switchOpen} allDevices={showBots ? allDevices : undefined} onLayoutChange={value => preference.current = value} />{/if}
</div>
