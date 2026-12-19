<script lang="ts">
  import { pageLifecycle } from "../../services/pageLifecycle";
  import { page } from '$app/state'
  import { callbackPath } from '../../pages/mcp/oauth'
  import { dashboardRelativePath } from '$lib/dashboardRoutes'
  import { onDestroy, onMount, type Snippet } from 'svelte';
  import { get } from 'svelte/store';
  import AuthGate from '../../components/auth/AuthGate.svelte';
  import AppShell from '../../shell/AppShell.svelte';
  import { provideDashboardHost } from "../../device/hostContext";
  import { createLocalHost } from "./host.svelte";
  import DeviceProvider from '../../device/DeviceProvider.svelte';
  import { DeviceRuntime } from '../../device/runtime';
  import { createApiAccess } from './apiAccess';
  import { consumeTokenFromUrl, loadTokenFromStorage, token } from './auth';

  let { children, handle: _handle }: { children: Snippet; handle?: string } = $props();
  let unsubscribeToken: (() => void) | undefined;
  loadTokenFromStorage();
  consumeTokenFromUrl();
  let device = $state.raw(new DeviceRuntime('local', createApiAccess()));

  provideDashboardHost(createLocalHost(() => device));

  onMount(() => {
    let previous = get(token).trim();
    const unsubscribe = pageLifecycle.subscribe(() => {
      device.lifecycle.stopDashboardRuntime();
      if (!pageLifecycle.suspended && previous) device.lifecycle.startDashboardRuntime();
    });
    unsubscribeToken = token.subscribe((value) => {
      const credential = value.trim();
      if (credential !== previous) {
        previous = credential;
        device.dispose();
        device = new DeviceRuntime('local', createApiAccess());
      }
      if (credential && !pageLifecycle.suspended) device.lifecycle.startDashboardRuntime();
    });
    return unsubscribe;
  });

  onDestroy(() => {
    unsubscribeToken?.();
    device.dispose();
  });
</script>

{#key device}
  <DeviceProvider {device} onboarding={!!$token.trim()}>
    {#if $token.trim()}
      {#if dashboardRelativePath(page.url.pathname) === callbackPath}
        {@render children()}
      {:else}
        <AppShell>{@render children()}</AppShell>
      {/if}
    {:else}
      <AuthGate />
    {/if}
  </DeviceProvider>
{/key}
