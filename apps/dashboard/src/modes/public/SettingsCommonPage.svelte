<script lang="ts">
  import AboutVersionsAndLinks from '../../components/settings/AboutVersionsAndLinks.svelte'
  import { t } from '$lib/i18n';
  import { onMount } from 'svelte';
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon';
  import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon';
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon';
  import UserIcon from 'phosphor-svelte/lib/UserIcon';
  import * as Avatar from '$lib/components/ui/avatar/index.js';
  import { Button } from '$lib/components/ui/button/index.js';
  import { Skeleton } from '$lib/components/ui/skeleton/index.js';
  import type { Snippet } from 'svelte'
  import SemanticSettingsSection from '../../components/settings/SemanticSettingsSection.svelte'
  import TeamSettingsSection from '../../components/settings/TeamSettingsSection.svelte'
  import AppearanceSettings from '../../components/settings/AppearanceSettings.svelte';
  import { deviceStateLabel } from '../../components/devices/deviceState';
  import { useDashboardHost } from '../../device/hostContext';
  import { loadRemoteAccess, type RemoteAccess } from './remoteAccessLoader.svelte';

  let {appearance, showAbout = true}: {appearance?: Snippet; showAbout?: boolean} = $props()
  import { tryUseCowork } from '../../features/cowork/context'
  const access = tryUseCowork()
  const host = useDashboardHost();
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
  {#if access?.cloudCoworkAllowed}<TeamSettingsSection />{/if}

  {#if host.activeDevice?.runtime}
    {#key host.activeDevice.runtime}
      <SemanticSettingsSection device={host.activeDevice.runtime} online={host.activeDevice.state === 'online'} />
    {/key}
  {/if}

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
          <span class="shrink-0 text-xs text-muted-foreground" role="status" aria-live="polite">
            {device.retryState === 'retrying'
              ? $t('devices.retrying')
              : device.retryState === 'failed'
                ? $t('devices.retryFailed')
                : $t(deviceStateLabel[device.state])}
          </span>
          {#if device.state === 'offline' || device.retryState === 'retrying'}
            <Button
              variant="outline"
              size="sm"
              disabled={device.retryState === 'retrying'}
              aria-label={$t(device.retryState === 'retrying' ? 'devices.retryingNamed' : 'devices.retryNamed', { name: device.name })}
              onclick={() => host.retryDevice(device.handle)}
            >
              {#if device.retryState === 'retrying'}<SpinnerGapIcon class="animate-spin" />{/if}
              {$t(device.retryState === 'retrying' ? 'devices.retrying' : 'common.retry')}
            </Button>
          {/if}
        </li>
      {:else}
        <li class="px-3 py-2.5 text-sm text-muted-foreground">{$t('devices.empty')}</li>
      {/each}
    </ul>
  </section>
  {#if showAbout}
    <section class="space-y-4" aria-labelledby="settings-about-title">
      <h2 id="settings-about-title" class="text-sm font-semibold text-heading">{$t('about.title')}</h2>
      <p class="text-sm text-muted-foreground">{$t('about.description')}</p>
      <AboutVersionsAndLinks />
    </section>
  {/if}
</div>
