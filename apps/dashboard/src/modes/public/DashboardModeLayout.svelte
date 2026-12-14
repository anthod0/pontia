<script lang="ts">
  import { callbackPath } from '../../pages/mcp/oauth'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import { t } from '$lib/i18n';
  import { onMount, type Snippet } from 'svelte';
  import { writable } from 'svelte/store';
  import { dashboardRelativePath, navigate } from '$lib/navigation';
  import { tabs } from '../../shell/mobile/tabs'
  import { rememberLastPageSearch, returnToLastPage } from '$lib/lastPage';
  import { PersistedState, textSerializer } from '$lib/storage';
  import UpdateNotifications from "./UpdateNotifications.svelte";
  import DashboardContent from "./DashboardContent.svelte";
  import { Button } from '$lib/components/ui/button'
  import English from '$lib/i18n/English.svelte'
  import ErrorPage from "../../pages/ErrorPage.svelte";
  import AppShell from '../../shell/AppShell.svelte';
  import { createDeviceConnections, type ConnectedDevice } from './deviceConnections';
  import { provideDashboardHost, type HostDevice } from '../../device/hostContext';
  import { loadedRemoteAccess, loadRemoteAccess } from './remoteAccessLoader.svelte';
  import { redirectToSignIn } from './signInRedirect';

  import { CoworkApi } from '../../features/cowork/api'
  import { provideCowork } from '../../features/cowork/context';
  import { cowork, readFile, coworkUpload, downloadFile } from './cowork/client';
  import { connectTeamWs } from './cowork/ws';
  import { createSummaryStore } from '../../features/cowork/summaryStore.svelte';
  import { deliver, deliverSelfTrigger } from './cowork/deliveryBridge';
  let { handle, routeId, children }: { routeId?: string | null; handle?: string; children: Snippet } = $props();
  const callback = $derived(routeId === '/[[handle=handle]]' + callbackPath);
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
    callback ? '/' : `${window.location.pathname}${window.location.search}${window.location.hash}`,
  ) : undefined);
  const confirmed = $derived(connections?.listConfirmed ?? falseState);

  let cloudCoworkAllowed = $state<boolean>();
  let permissionFailed = $state(false);
  let permissionAttempt = $state(0);
  $effect(() => {
    void permissionAttempt;
    if (!remote) return;
    permissionFailed = false;
    const controller = new AbortController();
    void remote.getCoworkEnabled(controller.signal).then(enabled => {
      if (!controller.signal.aborted) cloudCoworkAllowed = enabled;
    }).catch(() => { if (!controller.signal.aborted) permissionFailed = true; });
    return () => controller.abort();
  });
  const teamEnabled = $derived(
    cloudCoworkAllowed === true && hostDevices.some(device => device.coworkEnabled === true)
  );
  const teamDisabled = $derived(cloudCoworkAllowed && active &&
    (active.coworkEnabled === false || active.state === 'offline'));
  const api = new CoworkApi(cowork);
  const summary = createSummaryStore(api);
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

  provideCowork({
    get enabled() { return teamEnabled; },
    get cloudCoworkAllowed() { return cloudCoworkAllowed; },
    api, readFile, coworkUpload, downloadFile, deliver, deliverSelfTrigger, connectTeamWs, summary,
    async profile(signal) { return (await loadRemoteAccess()).getCloudProfile(signal); },
    get userId() { return userId; }
  });

  const onboarding = $derived(!signInUrl && $confirmed && !loadError && hostDevices.length === 0);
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
    get onboarding() { return onboarding; },
    get hasActiveCliSession() { return $hasActiveCliSession; },
    get checkingDevices() { return checkingDevices; },
    get loadingDevices() { return !moduleError && $loading; },
    selectDevice, retryActiveOrRefresh: retry, retryDevice: target => connections?.retry(target),
    checkDevices, openNewChat,
    openSettings() { if (activeHandle) void navigate('/settings/common', undefined, { scope: `/${activeHandle}` }); },
  });

  // A signed-out browser goes straight to Pontia sign-in, which returns to this page.
  $effect(() => {
    if (signInUrl && !callback && !inviteRoute && (!teamsRoute || cloudCoworkAllowed)) redirectToSignIn(signInUrl);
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
    const navigation = { scope: `/${target}`, deviceSwitch: true };
    if (options?.keepMobileTab && tabs.some(tab => tab.path === path)) {
      void navigate(path, undefined, navigation);
      return
    }
    if (handle && path.startsWith('/settings/')) {
      void navigate(path, undefined, navigation);
      return;
    }
    if (active?.runtime && (path.startsWith('/chat/') || path.startsWith('/bots/'))) {
      rememberLastPageSearch(active.runtime.id, window.location.search)
    }
    returnToLastPage();
    void navigate('/', undefined, navigation);
  }

  function openNewChat(): void {
    void navigate(activeHandle ? '/chat' : '/', undefined, { scope: activeHandle ? `/${activeHandle}` : '' });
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
    else if (moduleError || $error) {
      moduleError = null;
      void connections.refreshDevices();
    }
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

{#if activeUpdate}
  {#key activeUpdate}<UpdateNotifications update={activeUpdate} online={$activeStream === 'open'} />{/key}
{/if}

{#if callback}
  <DashboardContent {handle}>{@render children()}</DashboardContent>
{:else if teamsRoute}
  {#if cloudCoworkAllowed === false}
    <English><ErrorPage status={404} /></English>
  {:else if cloudCoworkAllowed && onboarding}
    <DashboardContent {handle}>{@render children()}</DashboardContent>
  {:else if teamEnabled || (cloudCoworkAllowed && inviteRoute && signInUrl)}
    {@render children()}
  {:else}
    <main class={permissionFailed || loadError || teamDisabled || active?.runtime?.systemSettings.failed
      ? 'grid min-h-svh place-content-center justify-items-center gap-4 p-6 text-center'
      : 'min-h-svh'}>
      {#if permissionFailed}
        <ErrorToast message={$t('teamSettings.loadFailed')} retry={() => permissionAttempt++} />
      {:else if loadError}<ErrorToast message={loadError} retry={retry} />
      {:else if teamDisabled && active}
        <h1 class="text-xl font-semibold text-heading">Team is turned off on this device.</h1>
        <Button variant="outline" href={'/' + active.handle + '/settings/common'}>Open Common settings</Button>
      {:else if active?.runtime?.systemSettings.failed}
        <ErrorToast message={$t('teamSettings.loadFailed')} retry={() => active?.runtime?.systemSettings.refresh()} />
      {:else}
        <header class="flex h-14 items-center gap-3 border-b px-5" aria-hidden="true">
          <Skeleton class="size-7 rounded-full" /><Skeleton class="h-4 w-28" />
        </header>
        <div class="mx-auto max-w-4xl px-3 py-5"><LoadingRows avatar /></div>
      {/if}
    </main>
  {/if}
{:else}
<AppShell>
  <DashboardContent {handle}>{@render children()}</DashboardContent>
</AppShell>
{/if}
