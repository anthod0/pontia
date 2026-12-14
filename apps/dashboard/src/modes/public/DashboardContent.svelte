<script lang="ts">
  import { callbackPath } from '../../pages/mcp/oauth'
  import type { Snippet } from 'svelte'
  import { t } from '$lib/i18n'
  import { dashboardRelativePath, navigate } from '$lib/navigation'
  import { useDashboardHost } from '../../device/hostContext'
  import ComposerDeviceSelect from './ComposerDeviceSelect.svelte';
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon';
  import { Button } from '$lib/components/ui/button/index.js';
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import NewChatPage from '../../pages/NewChatPage.svelte'
  import DashboardEntryPage from '../../pages/DashboardEntryPage.svelte';
  import BotEntryPage from '../../pages/BotEntryPage.svelte';
  import DeviceProvider from '../../device/DeviceProvider.svelte';
  import DeviceOnboarding from './DeviceOnboarding.svelte';
  import MobileBotChatSkeleton from '../../views/mobile/bots/MobileBotChatSkeleton.svelte';
  import BotChatSkeleton from '../../components/bots/BotChatSkeleton.svelte'
  import SessionConversationSkeleton from '$lib/components/session-chat/SessionConversationSkeleton.svelte'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import * as Empty from '$lib/components/ui/empty'
  let { handle, children }: { handle?: string; children: Snippet } = $props()
  const host = useDashboardHost()
  let currentLocation = $state(window.location.pathname);
  const currentPath = $derived(dashboardRelativePath(currentLocation));
  const device = $derived(host.activeDevice?.runtime ?? null)
  const fallback = $derived(host.devices[0])
  const missing = $derived(host.listConfirmed && !host.loadError && !host.signInUrl && handle && fallback && !host.activeDevice)
</script>

<svelte:window onpopstate={() => currentLocation = window.location.pathname} />

{#snippet deviceSelector(disabled: boolean)}
  {#if host.canSwitchDevice}
    <ComposerDeviceSelect devices={host.devices} selected={host.activeDevice} onSelect={handle => void navigate('/chat', undefined, { scope: '/' + handle, deviceSwitch: true })} {disabled} />
  {/if}
{/snippet}

{#if currentPath === callbackPath}
  {@render children()}
{:else if host.signInUrl}
  <div class="flex min-h-96 flex-col items-center justify-center gap-3 bg-surface p-4" role="status">
    <SpinnerGapIcon class="size-6 animate-spin text-primary" aria-hidden="true" />
    <p class="text-sm text-muted-foreground">{$t('auth.redirecting')}</p>
    <Button size="sm" variant="outline" href={host.signInUrl}>{$t('auth.signIn')}</Button>
  </div>
{:else if missing}
  <Empty.Root>
    <Empty.Header><Empty.Title>{$t('devices.notFound', { handle })}</Empty.Title></Empty.Header>
    <Button variant="outline" onclick={() => host.selectDevice(fallback.handle)}>{$t('devices.switchTo', { name: fallback.name })}</Button>
  </Empty.Root>
{:else if host.onboarding}
  <DeviceOnboarding hasActiveCliSession={host.hasActiveCliSession} checking={host.checkingDevices} onCheck={host.checkDevices} />
{:else if ['/settings', '/settings/common', '/settings/shortcuts'].includes(currentPath)}
  {@render children()}
{:else if device}
  {#key device}
    <DeviceProvider {device} onboarding>
      {#if handle && (currentPath === '/chat' || currentPath === '/new')}
        <NewChatPage routeScope={host.routeScope} {deviceSelector} />
      {:else if handle}
        {@render children()}
      {:else if currentPath === '/bot'}
        <BotEntryPage routeScope={host.routeScope} />
      {:else}
        <DashboardEntryPage routeScope={host.routeScope} />
      {/if}
    </DeviceProvider>
  {/key}
{:else if currentPath.startsWith('/bots/') || ['/', '/bot', '/bots'].includes(currentPath)}
  {#if isMobileShell()}<MobileBotChatSkeleton />{:else}<BotChatSkeleton />{/if}
{:else if currentPath.startsWith('/chat/')}
  <SessionConversationSkeleton />
{:else if currentPath === '/chat' || currentPath === '/new'}
  <div class="mx-auto flex h-full max-w-3xl flex-col items-center justify-center gap-4" aria-busy="true">
    <Skeleton class="size-20 rounded-full" /><Skeleton class="h-6 w-56" />
  </div>
{:else}
  <div class="space-y-4 py-6" aria-busy="true"><Skeleton class="h-6 w-48" /><Skeleton class="h-4 w-2/3" /></div>
{/if}
