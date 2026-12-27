<script lang="ts">
  import { callbackPath } from '../../pages/mcp/oauth'
  import { t } from '$lib/i18n';
  import { onMount, type Snippet } from 'svelte';
  import { writable } from 'svelte/store';
  import { dashboardRelativePath, navigate } from '$lib/navigation';
  import { tabs } from '../../shell/mobile/tabs'
  import { rememberLastPageSearch, returnToLastPage } from '$lib/lastPage';
  import { PersistedState, textSerializer } from '$lib/storage';
  import UpdateNotifications from "./UpdateNotifications.svelte";
  import DashboardContent from "./DashboardContent.svelte";
  import AppShell from '../../shell/AppShell.svelte';
  import { createDeviceConnections, type ConnectedDevice } from './deviceConnections';
  import { provideDashboardHost, type HostDevice } from '../../device/hostContext';
  import { loadedRemoteAccess, loadRemoteAccess } from './remoteAccessLoader.svelte';
  import { redirectToSignIn } from './signInRedirect';

  let { handle, routeId, children }: { routeId?: string | null; handle?: string; children: Snippet } = $props();
  const callback = $derived(routeId === '/[[handle=handle]]' + callbackPath);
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
    if (signInUrl && !callback) redirectToSignIn(signInUrl);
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
{:else}
<AppShell>
  <DashboardContent {handle}>{@render children()}</DashboardContent>
</AppShell>
{/if}
