<script lang="ts">
  import { base } from '$app/paths'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { useDashboardHost } from '../../../../../../device/hostContext'
  import CallbackUrl from '../../../../../../pages/mcp/CallbackUrl.svelte'
  import { oauthChannel, takeCallback } from '../../../../../../pages/mcp/oauth'

  const host = useDashboardHost()
  const login = takeCallback()
  let failure = $state('')
  let success = $state(false)
  let submitted = false
  const scope = $derived(base || host.routeScope)
  const back = $derived(login?.returnTo ?? (scope ? scope + '/settings/mcp' : '/'))

  $effect(() => {
    if (submitted || failure) return
    if (!login || !login.code || login.denied) {
      failure = $t(login?.denied ? 'mcp.denied' : 'mcp.invalidCallback')
      return
    }
    const device = host.devices.find(d => d.id === login.deviceId && d.handle === login.deviceHandle)
    if (host.signInUrl || device?.state === 'sign_in_required') {
      failure = $t('mcp.cloudLogin')
      return
    }
    if (host.loadError || (host.listConfirmed && !device) || (host.mode === 'public' && device?.state === 'offline')) {
      failure = $t('mcp.deviceUnavailable')
      return
    }
    if (!host.listConfirmed || !device?.runtime || (host.mode === 'public' && device.state !== 'online')) return
    submitted = true
    const { state, code, serverId, newTab } = login
    void device.runtime.api.callbackMcpOAuth(serverId, { code, state }).then(() => {
      success = true
      if (typeof BroadcastChannel !== 'undefined') {
        const channel = new BroadcastChannel(oauthChannel)
        channel.postMessage(login.deviceId)
        channel.close()
      }
      if (newTab) window.close()
    }).catch(() => failure = $t('mcp.callbackFailed'))
  })
</script>

<svelte:head>
  <title>{$t('mcp.oauth')} · Pontia</title>
</svelte:head>

<section class="mx-auto grid max-w-md justify-items-center gap-4 px-5 py-20 text-center">
  <h1 class="text-lg font-semibold">{$t('mcp.oauth')}</h1>
  {#if success}
    <p role="status" class="text-sm text-muted-foreground">{$t('mcp.success')}</p>
  {:else if failure}
    <p role="alert" class="text-sm text-muted-foreground">{failure}</p>
    <div class="w-full min-w-0 text-left"><CallbackUrl /></div>
  {:else}
    <p role="status" class="text-sm text-muted-foreground">{$t('mcp.connecting')}</p>
  {/if}
  {#if success || failure}
    <Button href={back} data-sveltekit-reload>{$t('mcp.back')}</Button>
  {/if}
</section>
