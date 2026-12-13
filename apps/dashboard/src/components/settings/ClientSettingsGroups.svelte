<script lang="ts">
  import { showErrorToast } from '$lib/errorToast'
  import { onMount } from 'svelte'
  import { useDeviceRuntime } from '../../device/context'
  import { agentClientDetailCache, type AgentClientDetailCache } from '../../features/settings/agentClientDetailCache'
  import { t, currentLocale } from '$lib/i18n'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import WrenchIcon from 'phosphor-svelte/lib/WrenchIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import { Switch } from '$lib/components/ui/switch/index.js'
  import * as Item from '$lib/components/ui/item/index.js'
  import * as AlertDialog from '$lib/components/ui/alert-dialog/index.js'
  import * as Dialog from '$lib/components/ui/dialog/index.js'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { createCopyFeedback } from '$lib/copyFeedback.svelte'
  import { formatRelativeTime } from '$lib/format'
  import { dashboardPath, navigate } from '$lib/navigation'
  import { cn } from '$lib/utils'
  import type { AgentClientAuthStatus, AgentClientView } from '../../api/types'
  import type { createAgentClients } from '../../features/settings/agentClients.svelte'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { preferredInstallMethod } from '../../features/settings/agentClientInstall'
  import ClientDefaultModel from './ClientDefaultModel.svelte'
  import AgentClientInstall from './AgentClientInstall.svelte'
  import AgentClientUsage from './AgentClientUsage.svelte'
  import AgentClientAccount from './AgentClientAccount.svelte'

  let {
    settings,
    client,
    mobile = false,
  }: { settings: ReturnType<typeof createAgentClients>; client: AgentClientView; mobile?: boolean } = $props()
  let auth = $state<AgentClientAuthStatus | null>()
  const device = useDeviceRuntime()
  let cache = $state.raw<AgentClientDetailCache>()
  let accountRevision = $state(0)
  onMount(() => {
    const lifetime = new AbortController()
    void device.access.uploadStorageScope().then((scope) => {
      if (lifetime.signal.aborted) return
      cache = agentClientDetailCache(scope, client)
      if (client.auth_supported) auth = cache.auth
    })
    return () => lifetime.abort()
  })
  const quotaSupported = $derived(
    (['codex', 'claude-agent'].includes(client.client_type) && client.client_key === 'default') ||
    (client.client_type === 'acp' && ['antigravity', 'kiro', 'grok'].includes(client.client_key))
  )
  const editableModel = $derived(client.client_type === 'acp'
    ? ['kiro', 'antigravity', 'grok'].includes(client.client_key)
    : client.client_key === 'default' && ['codex', 'pi', 'claude-agent', 'opencode'].includes(client.client_type))
  const accountReady = $derived(!client.auth_supported || auth !== undefined)
  const signedOut = $derived(auth?.state === 'unauthenticated' || auth?.state === 'expired')
  const apiKeyAccount = $derived(auth?.method_id === 'api_key' || auth?.method_id === 'env_api_key')
  const subscriptionAccount = $derived(
    auth?.state === 'authenticated' &&
    (!!auth.account?.plan ||
      auth.method_id === 'chatgpt_device_code' ||
      auth.method_id === 'grok_device_auth' ||
      client.client_key === 'antigravity')
  )
  let upgradeOpen = $state(false)

  const upgradeMethod = $derived(preferredInstallMethod(client))

  async function upgrade() {

    try {
      await settings.upgrade(client)
      upgradeOpen = false
    } catch (cause) {
      showErrorToast(cause)
    }
  }

  let resetOpen = $state(false)
  let outputOpen = $state(false)
  const copyFeedback = createCopyFeedback()

  const profilesPath = '/settings/agent-profiles'
  const detected = $derived(client.detection.status !== 'not_detected')
  const current = $derived(settings.operationFor(client))
  const operation = $derived(current?.action === 'setup' ? current : null)
  const cancelPending = $derived(settings.cancellingOperation || operation?.cancel_requested)
  const profileCount = $derived(settings.profileCount(client))
  const setupDisabled = $derived(settings.operationBusy || settings.loading)
  const showIntegration = $derived(!!client.setup_command && client.setup.status !== 'not_required')

  const row = 'min-h-14 flex-nowrap gap-3 rounded-none px-0 py-2.5'
  const title = $derived(cn('text-heading', mobile && 'text-15'))
  const description = $derived(cn('line-clamp-1 text-xs', mobile && 'text-13 leading-[18px]'))
  const wrap = 'line-clamp-none break-words [overflow-wrap:anywhere]'
  const separator = 'my-0 bg-foreground/6 dark:bg-foreground/7'
  const groupTitle = $derived(
    cn('mb-0.5 text-xs font-medium text-muted-foreground', mobile && 'text-13 leading-[18px]'),
  )
  const button = $derived(cn(mobile && 'h-9 px-3 text-sm'))
  // Borderless buttons at the row end pull their label to the same edge as switches and values.
  const lastGhost = $derived(mobile ? '-mr-3' : '-mr-2.5')

  async function copyLocation() {
    await copyFeedback.copy(client.detection.detail)
  }

  function restoreDefaults() {
    resetOpen = false
    void settings.reset(client)
  }
</script>

<div class="min-w-0">
  <section>
    <Item.Group class="gap-0">
      <AgentClientInstall {settings} {client} {mobile} />
      {#if (client.detection.status === 'not_detected' && (client.install?.methods.length ?? 0) > 0) || (current && !operation)}
        <Item.Separator class={separator} />
      {/if}
      <Item.Root class={row}>
        <Item.Content class="min-w-0 gap-0.5">
          <Item.Title class={title}>{$t('clients.enable')}</Item.Title>
          <Item.Description class={cn(description, wrap)}>{$t('clients.enableDescription')}</Item.Description>
        </Item.Content>
        <Item.Actions>
          <Switch
            aria-label={$t('clients.enableNamed', { name: client.name })}
            class={cn(mobile && 'after:-inset-x-2.5 after:-inset-y-3.5')}
            checked={client.enabled}
            disabled={settings.saving(client) || current?.status === 'running'}
            onCheckedChange={() => settings.toggle(client)}
          />
        </Item.Actions>
      </Item.Root>
      {#if detected && client.enabled && editableModel}
        <Item.Separator class={separator} />
        {#key client.id}
          <ClientDefaultModel {client} {mobile} />
        {/key}
      {/if}
      {#if detected}
        <Item.Separator class={separator} />
        <Item.Root
          class={cn(
            row,
            '-mx-3 w-auto rounded-item px-3',
            mobile ? '[a]:hover:bg-transparent [a]:active:bg-muted' : '[a]:hover:bg-muted/60',
          )}
        >
          {#snippet child({ props })}
            <a
              {...props}
              href={dashboardPath(profilesPath)}
              onclick={(event) => {
                event.preventDefault()
                void navigate(profilesPath)
              }}
            >
              <Item.Content class="min-w-0 gap-0.5">
                <Item.Title class={title}>{$t('clients.profiles')}</Item.Title>
                <Item.Description class={description}>{$t('clients.profilesDescription')}</Item.Description>
              </Item.Content>
              <Item.Actions class="gap-1.5 text-muted-foreground">
                <span class={description}
                  >{profileCount
                    ? $t('clients.profileCount', { count: profileCount })
                    : $t('clients.profilesUnused')}</span
                >
                <CaretRightIcon class="size-4" />
              </Item.Actions>
            </a>
          {/snippet}
        </Item.Root>
      {/if}
    </Item.Group>
  </section>

  <section class="mt-7">
    <h3 class={groupTitle}>{$t('clients.statusGroup')}</h3>
    <Item.Group class="gap-0">
      <Item.Root class={row}>
        <Item.Content class="min-w-0 gap-0.5">
          <Item.Title class={title}>{$t('clients.location')}</Item.Title>
          {#if client.detection.detail}
            <Item.Description
              class={cn(description, 'font-mono', mobile && wrap)}
              title={client.detection.detail}>{client.detection.detail}</Item.Description
            >
          {:else}
            <Item.Description class={cn(description, wrap)}
              >{client.detection.status === 'unknown'
                ? $t('clients.status.detectionUnknown')
                : $t('clients.locationMissing')}</Item.Description
            >
          {/if}
        </Item.Content>
        {#if client.detection.detail}
          <Item.Actions>
            <Button
              variant="ghost"
              size={mobile ? 'icon' : 'icon-sm'}
              class={cn(mobile && 'size-9 -mr-2.5')}
              aria-label={$t('clients.copyLocation')}
              title={$t('clients.copyLocation')}
              onclick={copyLocation}>{#if copyFeedback.confirmed}<CheckIcon />{:else}<CopyIcon />{/if}</Button
            >
          </Item.Actions>
        {/if}
      </Item.Root>
      {#if detected}
        <Item.Separator class={separator} />
        <Item.Root class={row}>
          <Item.Content class="min-w-0 gap-0.5">
            <Item.Title class={title}>{$t('clients.versionLabel')}</Item.Title>
            <Item.Description class={cn(description, wrap)}>
              <span class="font-mono text-foreground">{client.version ?? '—'}</span>
              {#if client.install} · {$t(`clients.provenance.${client.install.provenance}`)}{/if}
              {#if client.version_checked_at} · {$t('clients.versionChecked', { time: formatRelativeTime(client.version_checked_at, $currentLocale) })}{/if}
            </Item.Description>
            <Item.Description class={cn(description, wrap)}>
              {#if client.update_check.latest_version}{$t('clients.update.latestVersion', { version: client.update_check.latest_version })} · {/if}
              {$t(`clients.update.${client.update_check.status}`)}
              {#if client.update_check.stale} · {$t('clients.update.stale')}{/if}
              {#if client.update_check.error} · {client.update_check.error}{/if}
            </Item.Description>
            {#if !client.upgrade.supported}
              <Item.Description class={cn(description, wrap)}>{client.upgrade.unavailable_reason ?? $t('clients.update.unsupported')}</Item.Description>
            {/if}
          </Item.Content>
          <Item.Actions>
            {#if client.upgrade.supported && client.update_check.status === 'update_available'}
              <Button size="sm" class={button} disabled={settings.operationBusy || settings.loading} onclick={() => { upgradeOpen = true }}>{$t('clients.upgrade.title')}</Button>
            {/if}
          </Item.Actions>
        </Item.Root>
      {/if}
      {#if showIntegration}
        <Item.Separator class={separator} />
        <Item.Root class={row}>
          <Item.Content class="min-w-0 gap-0.5">
            <Item.Title class={title}>{$t('clients.integration')}</Item.Title>
            <Item.Description class={cn(description, wrap)}>
              {#if operation?.status === 'running'}
                <span class="inline-flex items-center gap-1.5"
                  ><CircleNotchIcon class="size-3 shrink-0 animate-spin" />{$t('clients.setupRunning')}</span
                >
              {:else if operation?.status === 'cancelled'}
                {$t('clients.install.outputStatus.cancelled')}
              {:else if operation?.status === 'failed'}
                <span class="text-destructive"
                  >{operation.error
                    ? $t('clients.setupFailedWith', { error: operation.error })
                    : $t('clients.status.setupFailed')}</span
                >
              {:else if operation?.status === 'succeeded'}
                {$t('clients.setupSucceeded')}
              {:else if client.setup.status === 'required'}
                <span class="block text-warning">{$t('clients.setupRequired', { detail: client.setup.detail ?? '' })}</span>
                <span class="block"
                  >{$t('clients.setupTerminal')} <code class="font-mono text-foreground">{client.setup_command}</code></span
                >
              {:else if client.setup.status === 'unknown'}
                <span class="text-warning">{client.setup.detail ?? $t('clients.status.setupUnknown')}</span>
              {:else}
                {$t('clients.setupInitialized')}
              {/if}
              {#if operation && settings.reconnecting}
                <span role="status" class="block">{$t('clients.setupReconnecting')}</span>
              {/if}
            </Item.Description>
          </Item.Content>
          <Item.Actions class="gap-1">
            {#if operation?.id}
              <Button variant="ghost" size="sm" class={button} onclick={() => (outputOpen = true)}
                >{$t('clients.viewOutput')}</Button
              >
            {/if}
            {#if operation?.status === 'running'}
              <Button variant="ghost" size="sm" class={cn(button, lastGhost)} disabled={cancelPending} onclick={() => void settings.cancelOperation()}
                >{$t(cancelPending ? 'clients.install.cancelling' : 'common.cancel')}</Button
              >
            {:else if !operation && client.setup.status === 'required'}
              <Button size="sm" class={button} disabled={setupDisabled} onclick={() => settings.setup(client)}
                ><WrenchIcon data-icon="inline-start" />{$t('clients.runSetup')}</Button
              >
            {:else}
              <Button
                variant="ghost"
                size="sm"
                class={cn(button, lastGhost)}
                disabled={setupDisabled}
                onclick={() => settings.setup(client)}
                >{operation?.status === 'failed'
                  ? $t('common.retry')
                  : operation?.status === 'succeeded' || client.setup.status === 'initialized'
                    ? $t('clients.reinitialize')
                    : $t('clients.runSetup')}</Button
              >
            {/if}
          </Item.Actions>
        </Item.Root>
      {/if}
      {#if detected}
        <Item.Separator class={separator} />
        {#key settings.detailRevision(client)}
          {#if cache}<AgentClientAccount {cache} {client} {mobile} bind:auth onAccountChange={() => accountRevision++} />{/if}
        {/key}
      {/if}
    </Item.Group>
  </section>

  {#if cache && detected && quotaSupported && accountReady && !signedOut && !apiKeyAccount}
    {#key `${settings.detailRevision(client)}:${accountRevision}`}
      <AgentClientUsage {cache} {client} {mobile} showSkeleton={subscriptionAccount} />
    {/key}
  {/if}

  {#if client.has_record}
    <section class="mt-8">
      <Item.Group class="gap-0">
        <Item.Root class={row}>
          <Item.Content class="min-w-0 gap-0.5">
            <Item.Title class={title}>{$t('clients.restoreDefault')}</Item.Title>
            <Item.Description class={cn(description, mobile && wrap)}>{$t('clients.restoreDescription')}</Item.Description>
          </Item.Content>
          <Item.Actions>
            <Button
              variant="ghost"
              size="sm"
              class={cn(button, lastGhost, 'text-destructive hover:bg-destructive/10 hover:text-destructive')}
              disabled={settings.saving(client) || settings.operationBusy}
              onclick={() => (resetOpen = true)}>{$t('clients.restoreDefault')}</Button
            >
          </Item.Actions>
        </Item.Root>
      </Item.Group>
    </section>
  {/if}
</div>

{#if mobile}
  <Sheet.Root bind:open={outputOpen}
    ><BottomSheet dismiss={() => (outputOpen = false)} aria-describedby={undefined}
      ><Sheet.Title>{$t('clients.setupOutput')}</Sheet.Title>
      <pre class="overflow-auto whitespace-pre-wrap p-3 text-xs">{operation?.output}</pre></BottomSheet
    ></Sheet.Root
  >
{:else}
  <Dialog.Root bind:open={outputOpen}>
    <Dialog.Content class="ring-0 shadow-lg sm:max-w-2xl" aria-describedby={undefined}>
      <Dialog.Header><Dialog.Title>{$t('clients.setupOutput')} · {client.name}</Dialog.Title></Dialog.Header>
      <pre
        class="max-h-[60vh] overflow-auto whitespace-pre-wrap break-words rounded-item bg-muted p-3 font-mono text-xs leading-5">{operation?.output}</pre>
    </Dialog.Content>
  </Dialog.Root>
{/if}

{#snippet restoreDescription()}
  {$t('clients.restoreBefore')} {client.name}{$t('clients.restoreAfter')}
{/snippet}

{#if mobile}
  <Sheet.Root bind:open={resetOpen}>
    <BottomSheet dismiss={() => (resetOpen = false)}>
      <Sheet.Title>{$t('clients.restoreConfirm')}</Sheet.Title>
      <Sheet.Description>{@render restoreDescription()}</Sheet.Description>
      <div class="flex justify-end gap-2 py-4">
        <Button variant="outline" onclick={() => (resetOpen = false)}>{$t('common.cancel')}</Button>
        <Button onclick={restoreDefaults}>{$t('clients.restoreDefault')}</Button>
      </div>
    </BottomSheet>
  </Sheet.Root>
{:else}
  <AlertDialog.Root bind:open={resetOpen}>
    <AlertDialog.Content>
      <AlertDialog.Header>
        <AlertDialog.Title>{$t('clients.restoreConfirm')}</AlertDialog.Title>
        <AlertDialog.Description>{@render restoreDescription()}</AlertDialog.Description>
      </AlertDialog.Header>
      <AlertDialog.Footer>
        <AlertDialog.Cancel>{$t('common.cancel')}</AlertDialog.Cancel>
        <AlertDialog.Action onclick={restoreDefaults}>{$t('clients.restoreDefault')}</AlertDialog.Action>
      </AlertDialog.Footer>
    </AlertDialog.Content>
  </AlertDialog.Root>
{/if}

<Dialog.Root bind:open={upgradeOpen}>
  <ResponsiveDialog mode="sheet" dismiss={() => (upgradeOpen = false)} class="sm:max-w-md">
    <Dialog.Header>
      <Dialog.Title>{$t('clients.upgrade.confirm', { name: client.name })}</Dialog.Title>
      <Dialog.Description>{client.version ?? '—'} → {client.update_check.latest_version ?? $t('clients.update.latest')}</Dialog.Description>
    </Dialog.Header>
    {#if upgradeMethod}
      <dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 text-sm">
        <dt>{$t('clients.install.method')}</dt><dd>{upgradeMethod.label}</dd>
        <dt>{$t('clients.install.source')}</dt><dd class="break-all">{upgradeMethod.source_summary}</dd>
      </dl>
    {/if}
    {#if client.upgrade.active_session_count != null}
      <p class="text-sm">{$t('clients.upgrade.sessions', { count: client.upgrade.active_session_count })}</p>
      <p class="text-sm text-muted-foreground">{$t('clients.upgrade.restartNotice')}</p>
    {/if}
    <Dialog.Footer>
      <Button variant="outline" onclick={() => (upgradeOpen = false)}>{$t('common.cancel')}</Button>
      <Button disabled={settings.operationBusy || !client.upgrade.supported} onclick={upgrade}>{$t('clients.upgrade.title')}</Button>
    </Dialog.Footer>
  </ResponsiveDialog>
</Dialog.Root>
