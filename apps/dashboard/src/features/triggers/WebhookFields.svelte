<script lang="ts">
  import { untrack } from 'svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { Input } from '$lib/components/ui/input'
  import { Button } from '$lib/components/ui/button'
  import Select from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import type { WebhookConfig, WebhookAuth } from '../../api/triggers'
  import { authLabel, triggerError } from './model'
  let {
    config = $bindable(),
    cooldown = $bindable(),
    adding = $bindable(),
  }: { config: WebhookConfig; cooldown: number; adding: boolean } = $props()
  const device = useDeviceRuntime()
  const names = createQuery(
    () => ({
      queryKey: [device.id, 'trigger-secrets'],
      enabled: device.id === 'local' && config.auth.mode !== 'none',
      queryFn: ({ signal }) => device.api.triggerSecrets(signal),
    }),
    () => device.queryClient,
  )
  let name = $state('')
  let value = $state('')
  let busy = $state(false)
  let error = $state('')
  const modes: WebhookAuth['mode'][] = [
    'hmac_sha256',
    'github_hmac_sha256',
    'standard_webhooks',
    'static_token',
    'none',
  ]
  const secret = $derived(config.auth.mode === 'none' ? '' : config.auth.secret_name)
  function changeMode(mode: WebhookAuth['mode']) {
    config.auth = mode === 'none' ? { mode } : { mode, secret_name: secret }
    adding = false
    value = ''
  }
  async function add() {
    busy = true
    error = ''
    try {
      const result = await device.api.createTriggerSecret(
        value ? { name: name.trim(), value } : { name: name.trim(), generate: true },
      )
      value = ''
      name = ''
      if (config.auth.mode !== 'none') config.auth.secret_name = result.name
      await names.refetch()
      adding = false
    } catch (e) {
      error = triggerError(e, $t)
    } finally {
      busy = false
    }
  }
  let eventText = $state(untrack(() => config.filters?.events?.join(', ') ?? ''))
  function events(text: string) {
    eventText = text
    config.filters = {
      ...config.filters,
      events: text
        .split(/[,，]/)
        .map((s) => s.trim())
        .filter(Boolean),
    }
  }
</script>

{#snippet select(
  label: string,
  options: readonly string[],
  current: string,
  set: (v: string) => void,
  display: (v: string) => string = String,
)}
  <div class="grid min-w-0 gap-1.5">
    {label}
    <Select
      {label}
      {options}
      keyOf={String}
      labelOf={display}
      value={current}
      onValueChange={set}
      triggerClass="w-full"
      disabled={busy}
    >
      {#snippet trigger()}<span class="truncate">
          {current ? display(current) : $t('hook.choose')}
        </span>{/snippet}
      {#snippet option(v)}{display(v)}{/snippet}
    </Select>
  </div>
{/snippet}
<div class="grid gap-3 sm:grid-cols-2">
  {@render select(
    $t('hook.preset'),
    ['generic', 'github'],
    config.preset,
    (v) => {
      config.preset = v === 'github' ? 'github' : 'generic'
      changeMode(v === 'github' ? 'github_hmac_sha256' : 'hmac_sha256')
    },
    (v) => (v === 'github' ? 'GitHub' : $t('hook.generic')),
  )}
  {@render select(
    $t('hook.auth'),
    modes,
    config.auth.mode,
    (v) => changeMode(v as WebhookAuth['mode']),
    (v) => authLabel(v as WebhookAuth['mode'], $t),
  )}
</div>
{#if config.auth.mode !== 'none'}
  {#if names.data}
    {#if adding}
      <div class="grid gap-2 rounded-item border p-3">
        <Input
          aria-label={$t('hook.secret')}
          placeholder={$t('hook.secret')}
          bind:value={name}
          disabled={busy}
        />
        <Input
          type="password"
          autocomplete="new-password"
          aria-label={$t('hook.value')}
          placeholder={$t('hook.value')}
          bind:value
          disabled={busy}
        />
        <small class="text-muted-foreground">{$t('hook.generate')}</small>
        {#if error}<p role="alert" class="text-destructive">{error}</p>{/if}
        <div class="flex justify-end gap-2">
          <Button
            variant="ghost"
            disabled={busy}
            onclick={() => {
              adding = false
              value = ''
              error = ''
            }}
          >
            {$t('common.cancel')}
          </Button>
          <Button disabled={busy || !name.trim()} onclick={add}>{$t('common.add')}</Button>
        </div>
      </div>
    {:else}
      <div class="grid grid-cols-[minmax(0,1fr)_auto] items-end gap-2">
        {@render select($t('hook.secret'), names.data, secret, (v) => {
          if (config.auth.mode !== 'none') config.auth.secret_name = v
        })}
        <Button variant="outline" onclick={() => (adding = true)}>{$t('hook.add')}</Button>
      </div>
    {/if}
  {:else}
    <label class="grid gap-1.5">{$t('hook.secret')}<Input bind:value={config.auth.secret_name} /></label>
    {#if !names.isLoading}<small class="text-muted-foreground">{$t('hook.local')}</small>{/if}
  {/if}
  {#if config.auth.mode === 'standard_webhooks'}<small class="text-muted-foreground">
      {$t('hook.standard')}
    </small>{/if}
{:else}<small class="text-warning-foreground">{$t('hook.unsigned')}</small>{/if}
<label class="grid gap-1.5">
  {$t('hook.events')}
  <Input
    value={eventText}
    placeholder={config.preset === 'github' ? 'push, pull_request' : 'deploy.failed, deploy.started'}
    oninput={(e) => events(e.currentTarget.value)}
  />
</label>
<details>
  <summary class="cursor-pointer font-medium">{$t('trigger.more')}</summary>
  <div class="mt-3 grid gap-3 sm:grid-cols-2">
    {#if config.auth.mode === 'hmac_sha256' || config.auth.mode === 'static_token'}
      {@const headers =
        config.auth.mode === 'static_token'
          ? ['x-webhook-secret', 'x-gitlab-token']
          : ['x-webhook-signature-256', 'x-hub-signature-256']}
      {@render select($t('hook.header'), headers, config.auth.header ?? headers[0], (v) => {
        if (config.auth.mode === 'hmac_sha256' || config.auth.mode === 'static_token') config.auth.header = v
      })}
    {/if}
    {#if config.auth.mode === 'hmac_sha256'}
      {@render select($t('hook.encoding'), ['hex', 'base64'], config.auth.encoding ?? 'hex', (v) => {
        if (config.auth.mode === 'hmac_sha256') config.auth.encoding = v === 'hex' ? 'hex' : 'base64'
      })}
      <label>
        {$t('hook.prefix')}<Input
          value={config.auth.prefix ?? 'sha256='}
          oninput={(e) => {
            if (config.auth.mode === 'hmac_sha256') config.auth.prefix = e.currentTarget.value
          }}
        />
      </label>
    {/if}
    <label>
      {$t('trigger.cooldown')} ({$t('hook.seconds')})<Input
        type="number"
        min={0}
        max={86400}
        bind:value={cooldown}
      />
    </label>
  </div>
</details>
