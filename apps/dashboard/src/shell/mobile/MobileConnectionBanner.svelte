<script lang="ts" module>
  import { SvelteSet } from 'svelte/reactivity'
  // Devices online at some point since the page opened; until then a device is connecting, not disconnected.
  const seenOnline = new SvelteSet<string>()
</script>

<script lang="ts">
  import { useDashboardHost } from '../../device/hostContext'
  import { readable } from 'svelte/store'
  import WifiSlashIcon from 'phosphor-svelte/lib/WifiSlashIcon'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  const host = useDashboardHost()
  const stream = $derived(host.activeDevice?.runtime?.connection.sseStatus ?? readable(null))
  const offline = $derived(host.activeDevice?.state === 'offline')
  $effect(() => {
    if (host.activeDevice?.state === 'online') seenOnline.add(host.activeDevice.handle)
  })
  const lost = $derived(!!host.activeDevice && seenOnline.has(host.activeDevice.handle))
  const unhealthy = $derived(offline || (lost && (host.connecting || $stream === 'error' || $stream === 'reconnecting' || $stream === 'connecting')))
  let visible = $state(false)
  $effect(() => {
    if (!unhealthy) { visible = false; return }
    const timer = setTimeout(() => visible = true, offline ? 0 : 3000)
    return () => clearTimeout(timer)
  })
</script>

{#if visible}
  <div class="flex justify-center px-4 pb-2">
    <div class="mobile-glass flex max-w-full items-center gap-2 rounded-full pl-3 pr-1">
      <WifiSlashIcon aria-hidden="true" class="size-4 shrink-0 text-warning" />
      <span role="status" class="min-w-0 text-13 leading-snug text-foreground">{$t('connection.lost')}</span>
      <Button variant="ghost" size="sm" class="min-h-11 min-w-11 rounded-full text-primary" onclick={host.retryActiveOrRefresh}>
        {$t('common.retry')}
      </Button>
    </div>
  </div>
{/if}
