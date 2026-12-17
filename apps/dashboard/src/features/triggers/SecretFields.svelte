<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import { onDestroy } from 'svelte'
  import Plus from 'phosphor-svelte/lib/PlusIcon'
  import Key from 'phosphor-svelte/lib/KeyIcon'
  import EyeIcon from 'phosphor-svelte/lib/EyeIcon'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import * as AlertDialog from '$lib/components/ui/alert-dialog/index.js'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import { toast } from 'svelte-sonner'
  import { copyText } from '$lib/copyText'
  import { ApiError } from '../../api/errors'
  import { t } from '$lib/i18n'
  import { Input } from '$lib/components/ui/input'
  import { Button } from '$lib/components/ui/button'
  import Select from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import { triggerError } from './model'
  let { secret = $bindable(), bearer = false, stripe = false, paddle = false, busy = $bindable(false), adding = $bindable() }: { secret: string; bearer?: boolean; stripe?: boolean; paddle?: boolean; busy?: boolean; adding: boolean } = $props()
  const requiredLabel = $derived(stripe ? $t('stripe.secret') : bearer ? $t('trigger.xToken') : null)
  const label = $derived(requiredLabel ?? $t('hook.secret'))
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

  let error = $state('')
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
  let deleting = $state(false)
  let deleteError = $state('')
  async function remove() {
    busy = true
    deleteError = ''
    try {
      await device.api.deleteTriggerSecret(secret)
      secret = ''
      deleting = false
      await names.refetch()
    } catch (e) {
      deleteError = e instanceof ApiError && e.code === 'secret_in_use'
        ? $t('hook.secretInUse')
        : $t('hook.deleteFailed')
    } finally {
      busy = false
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
      secret = result.name
      adding = false
      await names.refetch()
    } catch (e) {
      error = triggerError(e, $t)
    } finally {
      busy = false
    }
  }
</script>

{#if names.data}
  <div class="grid grid-cols-[minmax(0,1fr)_auto] items-end gap-2">
    <div class="grid min-w-0 gap-1.5">
      <span class="font-medium text-heading">{label}</span>
      <Select
        {label}
        options={names.data}
        keyOf={String}
        labelOf={String}
        value={secret}
        onValueChange={(v) => {
          if (v !== secret) hide()
          secret = v
        }}
        triggerClass="w-full"
        disabled={busy || adding || !names.data.length}
      >
        {#snippet trigger()}<span class="truncate">{secret || $t(names.data.length ? 'hook.choose' : 'hook.noSecrets')}</span>{/snippet}
        {#snippet option(v)}{v}{/snippet}
      </Select>
    </div>
    <Button
      variant="outline"
      disabled={adding || busy}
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
        aria-label={requiredLabel ?? $t(paddle ? 'trigger.paddleSecret' : 'hook.value')}
        placeholder={requiredLabel ?? $t(paddle ? 'trigger.paddleSecret' : 'hook.value')}
        bind:value
        disabled={busy}
      />
      {#if !requiredLabel && !paddle}<small class="text-muted-foreground">{$t('hook.generate')}</small>{/if}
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
        <Button disabled={busy || !name.trim() || ((requiredLabel !== null || paddle) && !value.trim())} onclick={add}>{$t('common.add')}</Button>
      </div>
    </div>
  {/if}
{:else}
  <label class="grid gap-1.5">{label}<Input bind:value={secret} /></label>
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
      disabled={!!pending || busy}
      title={$t(revealed ? 'hook.hideSecret' : 'hook.revealSecret')}
      aria-label={$t(revealed ? 'hook.hideSecret' : 'hook.revealSecret')}
      onclick={() => (revealed ? hide() : read('reveal'))}
    >
      {#if revealed}<EyeSlashIcon />{:else}<EyeIcon />{/if}
    </Button>
    <Button
      variant="ghost"
      size="icon-sm"
      disabled={!!pending || busy}
      title={$t('hook.copySecret')}
      aria-label={$t('hook.copySecret')}
      onclick={() => read('copy')}
    >
      <CopyIcon />
    </Button>
    <Button
      variant="ghost"
      size="icon-sm"
      disabled={busy}
      title={$t('hook.deleteSecret')}
      aria-label={$t('hook.deleteSecret')}
      onclick={() => {
        hide()
        deleteError = ''
        deleting = true
      }}
    >
      <TrashIcon />
    </Button>
  </div>
  <AlertDialog.Root open={deleting} onOpenChange={(open) => { if (!busy) deleting = open }}>
    <AlertDialog.Content>
      <AlertDialog.Header>
        <AlertDialog.Title class="wrap-anywhere">{$t('secrets.confirmDelete', { name: secret })}</AlertDialog.Title>
        <AlertDialog.Description>{$t('hook.deleteDescription')}</AlertDialog.Description>
      </AlertDialog.Header>
      {#if deleteError}<p role="alert" class="text-sm text-destructive">{deleteError}</p>{/if}
      <AlertDialog.Footer>
        <AlertDialog.Cancel disabled={busy}>{$t('common.cancel')}</AlertDialog.Cancel>
        <AlertDialog.Action disabled={busy} onclick={remove} variant="destructive">{$t('common.delete')}</AlertDialog.Action>
      </AlertDialog.Footer>
    </AlertDialog.Content>
  </AlertDialog.Root>
{/if}
