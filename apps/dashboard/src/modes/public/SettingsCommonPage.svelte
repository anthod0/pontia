<script lang="ts">
  import AboutLinks from '../../components/settings/AboutLinks.svelte'
  import ArrowCircleUpIcon from 'phosphor-svelte/lib/ArrowCircleUpIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import * as Alert from '$lib/components/ui/alert'
  import { t } from '$lib/i18n';
  import { onMount } from 'svelte';
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon';
  import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon';
  import UserIcon from 'phosphor-svelte/lib/UserIcon';
  import * as Avatar from '$lib/components/ui/avatar/index.js';
  import { Button } from '$lib/components/ui/button/index.js';
  import { Skeleton } from '$lib/components/ui/skeleton/index.js';
  import type { Snippet } from 'svelte'
  import { dashboardVersion } from "./deviceVersion";
  import AppearanceSettings from '../../components/settings/AppearanceSettings.svelte';
  import { deviceStateLabel } from '../../components/devices/deviceState';
  import { useDashboardHost } from '../../device/hostContext';
  import { loadRemoteAccess, type RemoteAccess } from './remoteAccessLoader.svelte';

  let {appearance}: {appearance?: Snippet} = $props()
  const host = useDashboardHost();
  const update = $derived(host.activeDevice?.update);
  const devices = $derived(host.devices);
  let profile = $state<Awaited<ReturnType<RemoteAccess['getCloudProfile']>> | null>(null);
  let accountUrl = $state<string | null>(null);
  let devicesUrl = $state<string | null>(null);
  let failed = $state(false);

  onMount(() => {
    const request = new AbortController();
    loadRemoteAccess()
      .then(async (remote) => {
        accountUrl = remote.cloudAccountUrl();
        devicesUrl = remote.cloudDevicesUrl();
        profile = await remote.getCloudProfile(request.signal);
      })
      .catch(() => {
        if (!request.signal.aborted) failed = true;
      });
    return () => request.abort();
  });
</script>

<div class="space-y-10">
  {#if appearance}{@render appearance()}{:else}<AppearanceSettings />{/if}

  <section class="space-y-4" aria-labelledby="settings-account-title">
    <div class="flex items-center justify-between gap-4">
      <h2 id="settings-account-title" class="text-sm font-semibold text-heading">{$t('account.title')}</h2>
      {#if accountUrl}
        <Button variant="outline" size="sm" href={accountUrl} target="_blank" rel="noopener">
          {$t('account.manage')}<ArrowSquareOutIcon data-icon="inline-end" />
        </Button>
      {/if}
    </div>
    <div class="flex min-w-0 items-center gap-3">
      {#if profile}
        <Avatar.Root size="lg">
          {#if profile.avatarUrl}<Avatar.Image src={profile.avatarUrl} alt="" referrerpolicy="no-referrer" />{/if}
          <Avatar.Fallback><UserIcon class="size-5" /></Avatar.Fallback>
        </Avatar.Root>
        <div class="min-w-0">
          <p class="truncate font-medium text-heading">{profile.displayName ?? $t('account.defaultName')}</p>
          <p class="text-xs text-muted-foreground">{$t('account.signedIn')}</p>
        </div>
      {:else if failed}
        <p class="text-sm text-muted-foreground">{$t('account.loadFailed')}</p>
      {:else}
        <Skeleton class="size-10 rounded-full" />
        <div class="space-y-1.5" role="status" aria-label={$t('account.loading')}>
          <Skeleton class="h-4 w-32" />
          <Skeleton class="h-3 w-24" />
        </div>
      {/if}
    </div>
  </section>

  <section class="space-y-4" aria-labelledby="settings-devices-title">
    <div class="flex items-center justify-between gap-4">
      <h2 id="settings-devices-title" class="text-sm font-semibold text-heading">{$t('devices.title')}</h2>
      {#if devicesUrl}
        <Button variant="outline" size="sm" href={devicesUrl} target="_blank" rel="noopener">
          {$t('devices.manage')}<ArrowSquareOutIcon data-icon="inline-end" />
        </Button>
      {/if}
    </div>
    <ul class="-mx-3" aria-label={$t('devices.title')}>
      {#each devices as device (device.handle)}
        <li class="flex items-center gap-3 px-3 py-2.5">
          <DesktopIcon class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
          <div class="min-w-0 flex-1">
            <p class="truncate font-medium text-heading">{device.name}</p>
            <p class="truncate font-mono text-xs text-muted-foreground">{device.handle}</p>
          </div>
          <span class="shrink-0 text-xs text-muted-foreground">{$t(deviceStateLabel[device.state])}</span>
          {#if device.state === 'offline'}
            <Button variant="outline" size="sm" aria-label={$t('devices.retryNamed', { name: device.name })} onclick={() => host.retryDevice(device.handle)}>{$t('common.retry')}</Button>
          {/if}
        </li>
      {:else}
        <li class="px-3 py-2.5 text-sm text-muted-foreground">{$t('devices.empty')}</li>
      {/each}
    </ul>
  </section>
  <section class="space-y-4" aria-labelledby="settings-about-title">
    <h2 id="settings-about-title" class="text-sm font-semibold text-heading">{$t('about.title')}</h2>
    <p class="text-sm text-muted-foreground">{$t('about.description')}</p>
    <dl class="space-y-2 text-sm">
      <div class="flex items-center justify-between gap-3">
        <dt>Dashboard</dt>
        <dd class="font-mono text-muted-foreground">{dashboardVersion}</dd>
      </div>
      <div class="flex items-center justify-between gap-3">
        <dt>pontiad</dt>
        <dd class="font-mono text-muted-foreground">{update?.version || '—'}</dd>
      </div>
    </dl>
    <div class="space-y-3">
      {#if update?.pendingTarget || update?.canUpdate}
        <Alert.Root role="status" class="items-center gap-x-3 rounded-panel border-primary/25 bg-primary/5 px-3 py-2.5 *:[svg]:translate-y-0 *:[svg]:text-primary has-data-[slot=alert-action]:grid-cols-[auto_1fr_auto] has-data-[slot=alert-action]:pr-3">
          {#if update.pendingTarget}
            <CircleNotchIcon class="size-4 animate-spin" />
          {:else}
            <ArrowCircleUpIcon class="size-4" />
          {/if}
          <Alert.Title class="text-heading">{update.pendingTarget ? $t('about.updating', { target: update.pendingTarget }) : $t('about.updateAvailable', { target: dashboardVersion })}</Alert.Title>
          <Alert.Description class="col-start-2 text-xs">{$t('version.reconnect')}</Alert.Description>
          {#if !update.pendingTarget}
            <Alert.Action class="static col-start-3 row-start-1 row-span-2">
              <Button size="sm" onclick={() => { if (update) update.confirming = true }}>{$t('version.now')}</Button>
            </Alert.Action>
          {/if}
        </Alert.Root>
      {/if}
      <AboutLinks version={update?.version} />
    </div>
  </section>
</div>
