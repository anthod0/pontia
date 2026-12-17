<script lang="ts">
  import { readable } from 'svelte/store'
  import { toast } from 'svelte-sonner'
  import { suppressStarPrompt } from '$lib/githubStar.svelte'
  import { t } from '$lib/i18n'
  import { useDashboardHost } from '../../device/hostContext'

  const host = useDashboardHost()
  const id = 'connection-status'
  const active = $derived(host.activeDevice)
  const idle = readable(null)
  const stream = $derived(active?.runtime?.connection.sseStatus ?? idle)
  let onlineHandle = $state<string>()
  let displayedLoss = false
  let release: (() => void) | undefined

  function clear() {
    release?.()
    release = undefined
    displayedLoss = false
    toast.dismiss(id)
  }

  const handle = $derived(active?.handle)
  let hidden = $state(typeof document !== 'undefined' && document.visibilityState === 'hidden')
  let resumeUntil = $state(0)
  let resumeLoss = false

  function visibilityChanged() {
    if (document.visibilityState === 'hidden') {
      hidden = true
      if (automaticLoss) clear()
    } else if (hidden && document.visibilityState === 'visible') {
      hidden = false
      resumeUntil = performance.now() + 5000
    }
  }

  $effect(() => {
    void handle
    resumeUntil = 0
    resumeLoss = false
    onlineHandle = undefined
    return clear
  })
  $effect(() => {
    if (active?.state === 'online') onlineHandle = active.handle
  })

  const deviceName = $derived(active?.name)
  const kind = $derived.by(() => {
    if (host.signInUrl || host.onboarding) return 'clear'
    if (host.loadingDevices) return 'listing'
    if (host.loadError && !active) return 'listError'
    if (!active) return host.routeScope && !host.listConfirmed ? 'listing' : 'clear'
    if (active.retryState === 'retrying') return 'retrying'
    if (active.retryState === 'failed') return 'retryFailed'
    if (active.state === 'offline') return 'offline'
    if (onlineHandle === active.handle && (active.state === 'connecting' ||
      $stream === 'connecting' || $stream === 'reconnecting' || $stream === 'error')) return 'lost'
    if (active.state === 'connecting') return 'connecting'
    return active.state === 'online' ? 'online' : 'clear'
  })

  const automaticLoss = $derived(kind === 'lost' || kind === 'offline')

  $effect(() => {
    const device = handle
    const state = kind
    if (!automaticLoss || hidden) resumeLoss = false
    if (automaticLoss && hidden) return
    if (state === 'clear') { clear(); return }
    if (state === 'online') {
      release?.()
      release = undefined
      if (displayedLoss) {
        toast.success($t('connection.reconnected'), { id, duration: 2500, dismissible: true, action: undefined })
        displayedLoss = false
      } else toast.dismiss(id)
      return
    }
    const name = deviceName
    const message = state === 'listing' ? $t('devices.loading')
      : state === 'retrying' ? $t('devices.retryingNamed', { name })
      : state === 'retryFailed' ? $t('devices.retryFailedNamed', { name })
      : state === 'connecting' ? $t('devices.connectingNamed', { name })
      : state === 'offline' ? $t('devices.offlineNamed', { name })
      : state === 'lost' ? $t('connection.lost') : host.loadError!
    const retry = $t('common.retry')
    const remaining = automaticLoss ? resumeUntil - performance.now() : 0
    // An automatic retry can change offline to lost just as the deadline expires.
    if (remaining > 0) resumeLoss = true
    const delay = resumeLoss ? Math.max(0, Math.ceil(remaining))
      : state === 'listing' ? 300 : state === 'lost' ? 3000
      : state === 'connecting' ? 400 : 0
    const timer = setTimeout(() => {
      if (device !== handle || state !== kind || (automaticLoss && document.visibilityState !== 'visible')) return
      release ??= suppressStarPrompt()
      const options = { id, class: 'connection-notice', duration: Infinity, dismissible: false }
      if (state === 'listing' || state === 'connecting' || state === 'retrying') toast.loading(message, { ...options, action: undefined })
      else {
        displayedLoss = automaticLoss || state === 'retryFailed'
        toast.warning(message, { ...options, action: { label: retry, onClick(event) {
          event.preventDefault()
          host.retryActiveOrRefresh()
        } } })
      }
    }, delay)
    return () => {
      clearTimeout(timer)
      if (state === 'offline' || state === 'retryFailed') toast.dismiss(id)
    }
  })
</script>

<svelte:document onvisibilitychange={visibilityChanged} />
