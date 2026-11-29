<script lang="ts" module>
  import { SvelteSet } from 'svelte/reactivity'
  // Devices online at some point since the page opened; until then a device is connecting, not disconnected.
  const seenOnline = new SvelteSet<string>()
</script>

<script lang="ts">
  import { suppressStarPrompt } from '$lib/githubStar.svelte'
  import { useDashboardHost } from '../../device/hostContext'
  import { readable } from 'svelte/store'
  import { toast } from 'svelte-sonner'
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
    if (!unhealthy || host.activeDevice?.update?.pendingTarget) { visible = false; return }
    const timer = setTimeout(() => visible = true, offline ? 0 : 3000)
    return () => clearTimeout(timer)
  })
  $effect(() => {
    if (!visible) return
    const endSuppression = suppressStarPrompt()
    const id = toast.warning($t('connection.lost'), {
      id: 'mobile-connection-lost',
      duration: Infinity,
      dismissible: false,
      action: {
        label: $t('common.retry'),
        onClick(event) {
          event.preventDefault()
          host.retryActiveOrRefresh()
        },
      },
    })
    return () => { endSuppression(); toast.dismiss(id) }
  })
</script>
