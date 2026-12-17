<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import { onDestroy } from 'svelte'
  import Plus from 'phosphor-svelte/lib/PlusIcon'
  import Key from 'phosphor-svelte/lib/KeyIcon'
  import EyeIcon from 'phosphor-svelte/lib/EyeIcon'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import { toast } from 'svelte-sonner'
  import { copyText } from '$lib/copyText'
  import { ApiError } from '../../api/errors'
  import { t } from '$lib/i18n'
  import { Input } from '$lib/components/ui/input'
  import { Button } from '$lib/components/ui/button'
  import Select from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import type { WebhookConfig, WebhookAuth } from '../../api/triggers'
  import { authLabel, triggerError } from './model'
  let { config = $bindable(), adding = $bindable() }: { config: WebhookConfig; adding: boolean } = $props()
  const device = useDeviceRuntime()
  const names = createQuery(
    () => ({
      queryKey: [device.id, 'trigger-secrets'],
      queryFn: ({ signal }) => device.api.triggerSecrets(signal),
    }),
    () => device.queryClient,
  )
  let name = $state('')
  let value = $state('')
  let revealed = $state('')
  let pending = $state<AbortController>()
  let busy = $state(false)
  let error = $state('')
  const modes: WebhookAuth['mode'][] = ['hmac_sha256', 'standard_webhooks']
  const secret = $derived(config.auth.secret_name)
  function changeMode(mode: WebhookAuth['mode']) {
    config.auth = { mode, secret_name: secret }
    hide()
    adding = false
    value = ''
  }
  function hide() {
    pending?.abort()
    pending = undefined
    revealed = ''
  }
  onDestroy(hide)

  async function read(action: 'reveal' | 'copy') {
    const controller = new AbortController()
    pending = controller
    try {
      const text = revealed || (await device.api.revealTriggerSecret(secret, controller.signal)).value
      if (controller.signal.aborted) return
      if (action === 'reveal') revealed = text
      else if (await copyText(text)) toast.success($t('common.copied'))
      else toast.error($t('secrets.copyFailed'))
    } catch {
      if (!controller.signal.aborted) toast.error($t('secrets.readFailed'))
    } finally {
      if (pending === controller) pending = undefined
    }
  }
  async function add() {
    busy = true
    error = ''
    try {
      const random = value ? '' : btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32))))
      const result = await device.api.createTriggerSecret({ name: name.trim(), value: value || random })
      revealed = random
      value = ''
      name = ''
      config.auth.secret_name = result.name
      adding = false
      await names.refetch()
    } catch (e) {
      error = triggerError(e, $t)
    } finally {
      busy = false
    }
  }
</script>

{#snippet select(
  label: string,
  options: readonly string[],
  current: string,
  set: (v: string) => void,
  disabled = false,
  display: (v: string) => string = String,
)}
  <div class="grid min-w-0 gap-1.5">
    <span class="font-medium text-heading">{label}</span>
    <Select
      {label}
      {options}
      keyOf={String}
      labelOf={display}
      value={current}
      onValueChange={set}
      triggerClass="w-full"
      disabled={busy || disabled}
    >
      {#snippet trigger()}<span class="truncate">
          {current ? display(current) : $t('hook.choose')}
        </span>{/snippet}
      {#snippet option(v)}{display(v)}{/snippet}
    </Select>
  </div>
{/snippet}
<div class="flex flex-wrap gap-1 rounded-action bg-muted p-1">
  {#each modes as mode}
    <Button
      class="flex-1"
      variant={config.auth.mode === mode ? 'outline' : 'ghost'}
      aria-pressed={config.auth.mode === mode}
      disabled={busy}
      onclick={() => {
        if (mode !== config.auth.mode) changeMode(mode)
      }}
    >
      {authLabel(mode)}
    </Button>
  {/each}
</div>
{#if config.auth.mode === 'hmac_sha256'}
  <div class="grid gap-3 sm:grid-cols-[2fr_1fr_1fr]">
    <label class="grid gap-1.5 font-medium">
      {$t('trigger.signatureHeader')}<Input
        placeholder="x-webhook-signature-256"
        bind:value={config.auth.header}
      />
    </label>
    <label class="grid gap-1.5 font-medium">
      {$t('trigger.prefix')}<Input placeholder="sha256=" bind:value={config.auth.prefix} />
    </label>
    {@render select($t('trigger.encoding'), ['hex', 'base64'], config.auth.encoding ?? 'hex', (v) => {
      if (config.auth.mode === 'hmac_sha256') config.auth.encoding = v as 'hex' | 'base64'
    })}
  </div>
  <button
    class="justify-self-start text-13 text-primary hover:underline"
    onclick={() =>
      (config.auth = {
        mode: 'hmac_sha256',
        secret_name: secret,
        header: 'x-hub-signature-256',
        prefix: 'sha256=',
        encoding: 'hex',
      })}
  >
    {$t('trigger.githubFormat')}
  </button>
{/if}
{#if names.data}
  <div class="grid grid-cols-[minmax(0,1fr)_auto] items-end gap-2">
    {@render select(
      $t('hook.secret'),
      names.data,
      secret,
      (v) => {
        if (v !== secret) hide()
        config.auth.secret_name = v
      },
      adding,
    )}
    <Button
      variant="outline"
      disabled={adding}
      onclick={() => {
        hide()
        adding = true
      }}
    >
      <Plus />{$t('hook.add')}
    </Button>
  </div>
  {#if adding}
    <div class="grid gap-2 border-l-2 pl-3.5">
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
  {/if}
{:else}
  <label class="grid gap-1.5">{$t('hook.secret')}<Input bind:value={config.auth.secret_name} /></label>
  {#if names.isError}
    <small role="alert" class="text-destructive">
      {names.error instanceof ApiError && names.error.status === 403
        ? $t('hook.denied')
        : $t('hook.loadFailed')}
    </small>
  {/if}
{/if}
{#if names.data && secret && !adding}
  <div
    class={[
      'flex min-w-0 items-center gap-1 rounded-item px-2 py-1',
      revealed ? 'bg-warning/10 text-warning-foreground' : 'bg-muted',
    ]}
  >
    <Key class="mx-1 shrink-0 text-muted-foreground" />
    <code class="min-w-0 flex-1 select-all whitespace-pre-wrap break-all text-xs">
      {revealed || '••••••••'}
    </code>
    <Button
      variant="ghost"
      size="icon-sm"
      disabled={!!pending}
      title={$t(revealed ? 'hook.hideSecret' : 'hook.revealSecret')}
      aria-label={$t(revealed ? 'hook.hideSecret' : 'hook.revealSecret')}
      onclick={() => (revealed ? hide() : read('reveal'))}
    >
      {#if revealed}<EyeSlashIcon />{:else}<EyeIcon />{/if}
    </Button>
    <Button
      variant="ghost"
      size="icon-sm"
      disabled={!!pending}
      title={$t('hook.copySecret')}
      aria-label={$t('hook.copySecret')}
      onclick={() => read('copy')}
    >
      <CopyIcon />
    </Button>
  </div>
{/if}
{#if config.auth.mode === 'standard_webhooks'}<small class="text-muted-foreground">
    {$t('hook.standard')}
  </small>{/if}
