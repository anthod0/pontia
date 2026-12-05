<script lang="ts">
  import { t } from '$lib/i18n';
  import { onMount, type Snippet } from 'svelte';
  import { writable } from 'svelte/store';
  import { dashboardRelativePath, navigate } from '$lib/navigation';
  import { toast } from 'svelte-sonner'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { tabs } from '../../shell/mobile/tabs'
  import { rememberLastPageSearch, returnToLastPage } from '$lib/lastPage';
  import { PersistedState, textSerializer } from '$lib/storage';
  import UpdateNotifications from "./UpdateNotifications.svelte";
  import DashboardContent from "./DashboardContent.svelte";
  import { Button } from '$lib/components/ui/button'
  import ErrorPage from "../../pages/ErrorPage.svelte";
  import AppShell from '../../shell/AppShell.svelte';
  import { createDeviceConnections, type ConnectedDevice } from './deviceConnections';
  import { provideDashboardHost, type HostDevice } from '../../device/hostContext';
  import { loadedRemoteAccess, loadRemoteAccess } from './remoteAccessLoader.svelte';
  import { redirectToSignIn } from './signInRedirect';

  import { provideCowork } from '../../features/cowork/context';
  import { cowork, coworkFetch, coworkUpload, downloadFile } from './cowork/client';
  import { watchTeamBots } from './cowork/localSync';
  import { connectTeamWs } from './cowork/ws';
  import { createSummaryStore } from '../../features/cowork/summaryStore.svelte';
  import { deliver, deliverSelfTrigger } from './cowork/deliveryBridge';
  let { handle, routeId, children }: { routeId?: string | null; handle?: string; children: Snippet } = $props();
  const teamsRoute = $derived(routeId?.startsWith('/teams') ?? false);
  const inviteRoute = $derived(routeId === '/teams/join/[code]');
  let connections = $state.raw<ReturnType<typeof createDeviceConnections> | null>(null);
  const emptyDevices = writable<ConnectedDevice[]>([]);
  const initialLoading = writable(true);
  const noError = writable<string | null>(null);
  const falseState = writable(false);
  const devices = $derived(connections?.devices ?? emptyDevices);
  const hasActiveCliSession = $derived(connections?.hasActiveCliSession ?? falseState);
  const loading = $derived(connections?.loading ?? initialLoading);
  const error = $derived(connections?.error ?? noError);
  const signInRequired = $derived(connections?.signInRequired ?? falseState);
  const remote = $derived(loadedRemoteAccess());
  let moduleError = $state<string | null>(null);
  let disposed = false;
  let loadingModule = false;
  const lastHandle = new PersistedState('pontia.lastDeviceHandle', null, textSerializer);
  const previousHandle = new PersistedState('pontia.previousDeviceHandle', null, textSerializer);
  // The device shown before the active one changed; starts from the last device of the previous visit.
  let shownHandle = lastHandle.current;
  const hostDevices = $derived($devices.map((target): HostDevice => ({
    coworkEnabled: target.runtime?.systemSettings.ready ? target.runtime.systemSettings.enabled : undefined,
    id: target.deviceId, update: target.update, handle: target.handle, name: target.name, runtime: target.runtime,
    state: target.state === 'sign-in-required' ? 'sign_in_required' : target.state, retryState: target.retryState,
  })));
  // The routed device is active; the root uses the last routed device, then the first listed one.
  const activeHandle = $derived(handle ||
    (hostDevices.some(target => target.handle === lastHandle.current) ? lastHandle.current! : hostDevices[0]?.handle));
  const activeUpdate = $derived($devices.find(target => target.handle === activeHandle)?.update);
  const active = $derived(hostDevices.find(target => target.handle === activeHandle));
  const idleStream = writable(null);
  const activeStream = $derived(active?.runtime?.connection.sseStatus ?? idleStream);
  // The device shown before the active one, while it is still listed.
  const previous = $derived(previousHandle.current === activeHandle ? undefined
    : hostDevices.find(target => target.handle === previousHandle.current));
  const loadError = $derived($error ?? moduleError);
  const signInUrl = $derived($signInRequired ? remote?.dashboardSignInUrl(
    `${window.location.pathname}${window.location.search}${window.location.hash}`,
  ) : undefined);
  const confirmed = $derived(connections?.listConfirmed ?? falseState);

  let cloudCoworkAllowed = $state<boolean>();
  $effect(() => {
    if (!remote) return;
    const controller = new AbortController();
    void remote.getCoworkEnabled(controller.signal).then(enabled => {
      if (!controller.signal.aborted) cloudCoworkAllowed = enabled;
    }).catch(() => { if (!controller.signal.aborted) cloudCoworkAllowed = false; });
    return () => controller.abort();
  });
  const deviceCoworkEnabled = $derived(active ? active.coworkEnabled : ($confirmed && !hostDevices.length ? true : undefined));
  const teamEnabled = $derived(cloudCoworkAllowed === true && deviceCoworkEnabled === true);
  const summary = createSummaryStore(cowork);
  const userId = $derived.by(() => {
    // Reconciliation publishes the device list even when the new account has no devices.
    void $devices;
    return $confirmed && !$signInRequired ? connections?.userId ?? null : null;
  });
  $effect(() => {
    if (teamEnabled && userId) {
      summary.start();
      return () => summary.stop();
    }
  });

  $effect(() => {
    if (!teamEnabled || !userId) return;
    const stops = summary.teams.map(team => watchTeamBots(team.id, userId!, hostDevices));
    return () => stops.forEach(stop => stop());
  });

  provideCowork({
    get enabled() { return teamEnabled; },
    get cloudCoworkAllowed() { return cloudCoworkAllowed; },
    cowork, coworkFetch, coworkUpload, downloadFile, deliver, deliverSelfTrigger, connectTeamWs, summary,
    async profile(signal) { return (await loadRemoteAccess()).getCloudProfile(signal); },
    get userId() { return userId; }
  });

  provideDashboardHost({
    mode: 'public',
    get devices() { return hostDevices; },
    get activeDevice() { return active ?? null; },
    get previousDevice() { return previous ?? null; },
    get canSwitchDevice() { return hostDevices.length > 1; },
    get routeScope() { return activeHandle ? `/${activeHandle}` : undefined; },
    get listConfirmed() { return $confirmed; },
    get signInUrl() { return signInUrl; },
    get loadError() { return loadError; },
    get onboarding() { return !signInUrl && $confirmed && !loadError && hostDevices.length === 0; },
    get hasActiveCliSession() { return $hasActiveCliSession; },
    get checkingDevices() { return checkingDevices; },
    get loadingDevices() { return !moduleError && $loading; },
    selectDevice, retryActiveOrRefresh: retry, retryDevice: target => connections?.retry(target),
    checkDevices, openNewChat,
    openSettings() { if (activeHandle) void navigate('/settings/common', undefined, { scope: `/${activeHandle}` }); },
  });

  // A signed-out browser goes straight to Pontia sign-in, which returns to this page.
  $effect(() => {
    if (signInUrl && !inviteRoute && (!teamsRoute || cloudCoworkAllowed)) redirectToSignIn(signInUrl);
  });

  $effect(() => {
    if (handle && hostDevices.some(target => target.handle === handle)) rememberDevice(handle);
  });

  $effect(() => {
    const current = active?.handle;
    if (!current || current === shownHandle) return;
    if (hostDevices.some(target => target.handle === shownHandle)) rememberPreviousDevice(shownHandle!);
    shownHandle = current;
  });

  function rememberDevice(target: string): void {
    lastHandle.current = target;
  }

  function rememberPreviousDevice(target: string): void {
    previousHandle.current = target;
  }

  // Settings keep their section; elsewhere the target device reopens its last chat.
  function selectDevice(target: string, options?: { keepMobileTab?: boolean }): void {
    const path = dashboardRelativePath();
    if (options?.keepMobileTab && tabs.some(tab => tab.path === path)) {
      void navigate(path, undefined, { scope: `/${target}` }).then(() => {
        if (!isMobileShell()) toast.success($t('mobile.switched', {name: hostDevices.find(device => device.handle === target)?.name ?? target}))
      })
      return
    }
    if (handle && path.startsWith('/settings/')) {
      void navigate(path, undefined, { scope: `/${target}` });
      return;
    }
    if (active?.runtime && (path.startsWith('/chat/') || path.startsWith('/bots/'))) {
      rememberLastPageSearch(active.runtime.id, window.location.search)
    }
    returnToLastPage();
    void navigate('/', undefined, { scope: `/${target}` });
  }

  function openNewChat(): void {
    void navigate('/', undefined, { scope: activeHandle ? `/${activeHandle}` : '' });
  }

  async function start(): Promise<void> {
    if (loadingModule) return;
    loadingModule = true;
    moduleError = null;
    try {
      const access = await loadRemoteAccess();
      if (disposed) return;
      connections = createDeviceConnections(access);
      await connections.refreshDevices();
    } catch {
      if (!disposed) moduleError = $t('devices.remoteAccessFailed');
    } finally {
      loadingModule = false;
    }
  }

  let checkingDevices = $state(false);

  async function checkDevices(): Promise<boolean> {
    checkingDevices = true;
    try {
      await connections?.refreshDevices();
      return $devices.length > 0;
    } finally {
      checkingDevices = false;
    }
  }

  function retry(): void {
    if (!connections) void start();
    else if (active) connections.retry(active.handle);
    else void connections.refreshDevices();
  }

  onMount(() => {
    void start();
    return () => {
      disposed = true;
      connections?.dispose();
    };
  });
</script>

<svelte:window onfocus={() => connections?.focus()} ononline={() => connections?.focus()} />
<svelte:document onvisibilitychange={() => {
  if (document.visibilityState === 'visible') connections?.focus();
}} />

{#if activeUpdate}
  {#key activeUpdate}<UpdateNotifications update={activeUpdate} online={$activeStream === 'open'} />{/key}
{/if}

{#if teamsRoute}
  {#if cloudCoworkAllowed === false || moduleError}
    <ErrorPage status={404} />
  {:else if teamEnabled || (cloudCoworkAllowed && inviteRoute && signInUrl)}
    {@render children()}
  {:else}
    <main class="grid min-h-svh place-content-center justify-items-center gap-4 p-6 text-center">
      {#if cloudCoworkAllowed && active && deviceCoworkEnabled === false}
        <h1 class="text-xl font-semibold text-heading">{$t('teamSettings.disabled')}</h1>
        <Button variant="outline" href={'/' + active.handle + '/settings/common'}>{$t('teamSettings.openSettings')}</Button>
      {:else if active?.runtime?.systemSettings.failed || loadError}
        <Button variant="outline" onclick={() => active?.runtime ? active.runtime.systemSettings.refresh() : retry()}>{$t('common.retry')}</Button>
      {:else}
        <p role="status" class="text-sm text-muted-foreground">{$t('common.loading')}</p>
      {/if}
    </main>
  {/if}
{:else}
<AppShell>
  <DashboardContent {handle}>{@render children()}</DashboardContent>
</AppShell>
{/if}
