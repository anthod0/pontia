<script lang="ts">
  import { invalidateAgentClient } from '../../queries/agentClients'
  import type { AgentClientDetailCache } from '../../features/settings/agentClientDetailCache'
  import { onMount } from 'svelte'
  import { t } from '$lib/i18n'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Item from '$lib/components/ui/item/index.js'
  import { createCopyFeedback } from '$lib/copyFeedback.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import { cn } from '$lib/utils'
  import type { AgentClientAuthStatus, AgentClientView } from '../../api/types'
  import AgentClientLoginDialog from './AgentClientLoginDialog.svelte'

  let { cache, client, onAccountChange, mobile = false, auth = $bindable() }: { onAccountChange: () => void; cache: AgentClientDetailCache; client: AgentClientView; mobile?: boolean; auth?: AgentClientAuthStatus | null } = $props()
  const device = useDeviceRuntime()
  let loading = $state(false)
  let error = $state('')
  let logoutError = $state('')
  let signingOut = $state(false)
  let loginOpen = $state(false)
  const copyFeedback = createCopyFeedback()

  const guidance = $derived(client.install?.auth)
  const command = $derived(guidance?.headless_login_command ?? guidance?.login_command)
  const title = $derived(cn('text-heading', mobile && 'text-15'))
  const description = $derived(cn('line-clamp-none break-words text-xs [overflow-wrap:anywhere]', mobile && 'text-13 leading-[18px]'))

  const lifetime = new AbortController()
  let check: AbortController
  onMount(() => {
    if (client.auth_supported) {
      auth = cache.auth
      void refresh()
    }
    return () => {
      lifetime.abort()
      check?.abort()
    }
  })

  function updateAuth(value: AgentClientAuthStatus) {
    if (lifetime.signal.aborted) return
    error = ''
    if (value.state === 'unauthenticated' || value.state === 'expired' || value.method_id === 'api_key') cache.saveQuota(null)
    cache.saveAuth(value)
    auth = value
  }

  function accountChanged(value: AgentClientAuthStatus) {
    check?.abort()
    loading = false
    cache.saveQuota(null)
    updateAuth(value)
    onAccountChange()
    invalidateAgentClient(device, client)
  }

  async function refresh() {
    check?.abort()
    check = new AbortController()
    const { signal } = check
    loading = !auth
    error = ''
    try {
      const value = await device.api.getAgentClientAuth(client, { signal })
      if (signal.aborted) return
      if (value.state === 'unknown') {
        auth ??= value
        error = value.detail ?? $t('clients.account.unknown')
      } else {
        updateAuth(value)
      }
    } catch (cause) {
      if (signal.aborted) return
      auth ??= null
      error = cause instanceof Error ? cause.message : String(cause)
    } finally {
      if (!signal.aborted) loading = false
    }
  }

  async function copyCommand() {
    await copyFeedback.copy(command)
  }

  async function signOut() {
    if (signingOut) return
    signingOut = true
    logoutError = ''
    try {
      accountChanged(await device.api.logoutAgentClient(client))
    } catch (cause) {
      logoutError = cause instanceof Error ? cause.message : String(cause)
    } finally {
      signingOut = false
    }
  }
</script>

<Item.Root class="min-h-14 flex-nowrap items-start gap-3 rounded-none px-0 py-2.5">
  <Item.Content class="min-w-0 gap-1">
    <Item.Title class={title}>{$t('clients.account.title')}</Item.Title>
    <Item.Description class={description}>
      {#if logoutError}<span class="text-warning">{logoutError}</span>
      {:else if loading}
        <span class="inline-flex items-center gap-1.5"><CircleNotchIcon class="size-3 animate-spin" />{$t('clients.account.checking')}</span>
      {:else if error && !auth}
        <span class="text-warning">{error}</span>
      {:else if auth?.state === 'authenticated'}
        {$t('clients.account.authenticated', { account: auth.account?.label ?? auth.account?.plan ?? client.name })}
      {:else if auth?.state === 'unauthenticated' || auth?.state === 'expired'}
        <span class="text-warning">{$t('clients.account.notSignedIn')}</span>
      {:else if command}
        {$t('clients.account.terminal')}
      {:else if auth?.detail}
        <span class="text-warning">{auth.detail}</span>
      {:else}
        {$t('clients.account.unknown')}
      {/if}
    </Item.Description>
    {#if error && client.auth_supported}
      <Button variant="ghost" size="sm" onclick={refresh}>{$t('common.retry')}</Button>
    {/if}
    {#if (!client.auth_supported || auth?.methods.length === 0) && auth?.state !== 'authenticated' && command}
      <div class="mt-1 flex min-w-0 items-center gap-1 rounded-item bg-muted px-2 py-1">
        <code class="min-w-0 flex-1 truncate font-mono text-xs text-foreground" title={command}>{command}</code>
        <Button variant="ghost" size="icon-sm" class="-my-1 -mr-1" aria-label={$t(copyFeedback.confirmed ? 'common.copied' : 'clients.account.copyCommand')} onclick={copyCommand}>{#if copyFeedback.confirmed}<CheckIcon />{:else}<CopyIcon />{/if}</Button>
      </div>
      {#if guidance?.env_vars.length}<p class="mt-1">{$t('clients.account.env', { vars: guidance.env_vars.join('、') })}</p>{/if}
    {/if}
  </Item.Content>
  {#if (auth?.state === 'authenticated' && auth.supports_logout) || ((auth?.state === 'unauthenticated' || auth?.state === 'expired') && auth.methods.length) || guidance?.docs_url}
    <Item.Actions class="gap-1">
      {#if auth?.state === 'authenticated' && auth.supports_logout}
        <Button variant="ghost" size="sm" disabled={signingOut} onclick={signOut}>{#if signingOut}<CircleNotchIcon data-icon="inline-start" class="animate-spin" />{/if}{$t('clients.account.signOut')}</Button>
      {:else if (auth?.state === 'unauthenticated' || auth?.state === 'expired') && auth.methods.length}
        <Button size="sm" onclick={() => (loginOpen = true)}>{$t('clients.account.signIn')}</Button>
      {/if}
      {#if guidance?.docs_url}
      <Button variant="ghost" size="sm" href={guidance.docs_url} target="_blank" rel="noreferrer">{$t('clients.account.docs')}<ArrowSquareOutIcon data-icon="inline-end" /></Button>
      {/if}
    </Item.Actions>
  {/if}
</Item.Root>

{#if auth && (loginOpen || auth.methods.length)}
  <AgentClientLoginDialog bind:open={loginOpen} {client} {auth} onSignedIn={accountChanged} />
{/if}
