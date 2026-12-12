<script lang="ts">
  import { tick } from 'svelte'
  import * as Dialog from '$lib/components/ui/dialog'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Label } from '$lib/components/ui/label'
  import { t } from '$lib/i18n'
  import { secretSizeValid } from '$lib/uploads/secretMask'
  import EyeIcon from 'phosphor-svelte/lib/EyeIcon'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  import TextAlignLeftIcon from 'phosphor-svelte/lib/TextAlignLeftIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'

  import { useDeviceRuntime } from '../../device/context'
  import type { DeviceSecret } from '../../api/types'
  import { ApiError } from '../../api/errors'

  const device = useDeviceRuntime()
  let {editing = null, suggestion, onDismiss, open = $bindable(false), onConfirm, onClose}: {
    suggestion?: { name: string; value: string }
    onDismiss?: () => void
    editing?: DeviceSecret | null
    open: boolean
    onConfirm: (secret: DeviceSecret) => void
    onClose: () => void
  } = $props()
  const id = $props.id()
  let value = $state('')
  let label = $state('')
  let multiline = $state(false)
  let visible = $state(false)
  let field = $state<HTMLTextAreaElement | null>(null)
  const protections = {autocomplete:'new-password', spellcheck:false, autocorrect:'off', autocapitalize:'off'} as const
  const validValue = $derived(secretSizeValid(value))
  const name = $derived(label.trim())
  const validLabel = $derived(/^[a-zA-Z0-9_-][a-zA-Z0-9_.-]{0,254}$/.test(name) && !name.includes('..'))
  const showLabelError = $derived(!!label && !validLabel)
  let names = $state<string[]>([])
  let loading = $state(false)
  let saving = $state(false)
  let error = $state('')
  const existingName = $derived(names.find(existing => existing.toLowerCase() === name.toLowerCase()))

  $effect(() => {
    if (!open) return
    value = suggestion?.value ?? ''
    multiline = /[\r\n]/.test(suggestion?.value ?? '')
    label = suggestion?.name ?? editing?.name ?? ''
    error = ''
    if (editing) {
      loading = false
      return
    }
    const controller = new AbortController()
    loading = true
    names = []
    device.api.listSecrets(controller.signal).then(rows => {
      if (!controller.signal.aborted) names = rows.map(row => row.name)
    }).catch(reason => {
      if (!controller.signal.aborted) error = reason.message
    }).finally(() => { if (!controller.signal.aborted) loading = false })
    return () => controller.abort()
  })

  function close() {
    value = ''
    label = ''
    visible = false
    multiline = false
    open = false
  }
  function dismiss() {
    close()
    onDismiss?.()
  }
  async function confirm(event: SubmitEvent) {
    event.preventDefault()
    if (!validValue || !validLabel || saving || loading) return
    saving = true
    error = ''
    try {
      const secret = await device.api.saveSecret(name, value, !!editing || !!existingName)
      onConfirm(secret)
      close()
    } catch (reason) {
      if (reason instanceof ApiError && reason.code === 'secret_exists') names.push(name)
      else error = reason instanceof Error ? reason.message : String(reason)
    } finally {
      saving = false
    }
  }
  // Textarea selection offsets count CRLF as one character.
  function rawOffset(offset: number) {
    let raw = 0
    for (let i = 0; i < offset; i++) {
      raw += value.startsWith('\r\n', raw) ? 2 : 1
    }
    return raw
  }
  function editMultiline(input: HTMLTextAreaElement) {
    const previous = value.replace(/\r\n?/g, '\n')
    const next = input.value
    let start = 0
    while (start < input.selectionStart && previous[start] === next[start]) start++
    let oldEnd = previous.length
    let newEnd = next.length
    while (oldEnd > start && newEnd > start && previous[oldEnd - 1] === next[newEnd - 1]) {
      oldEnd--
      newEnd--
    }
    value = value.slice(0, rawOffset(start)) + next.slice(start, newEnd) + value.slice(rawOffset(oldEnd))
  }
  function paste(event: ClipboardEvent) {
    const text = event.clipboardData?.getData('text') ?? ''
    if (!/[\r\n]/.test(text)) return
    event.preventDefault()
    const input = event.currentTarget as HTMLInputElement
    const start = input.selectionStart ?? 0
    value = value.slice(0,rawOffset(start)) + text + value.slice(rawOffset(input.selectionEnd ?? start))
    multiline = true
    const caret = start + text.replace(/\r\n/g, "\n").length
    void tick().then(() => {field?.focus(); field?.setSelectionRange(caret, caret)})
  }
</script>
<Dialog.Root bind:open={() => open, next => { if (!next && !saving) dismiss() }}>
  <ResponsiveDialog mode="sheet" class="sm:max-w-md" dismiss={() => { if (!saving) dismiss() }} showCloseButton={!saving} onCloseAutoFocus={event => {event.preventDefault(); onClose()}}>
    <Dialog.Header>
      <Dialog.Title class="wrap-anywhere pr-9 leading-snug">{editing ? $t('secrets.rotateTitle', {name: editing.name}) : $t(suggestion ? 'secrets.detected' : 'secrets.add')}</Dialog.Title>
      <Dialog.Description>{$t(editing ? 'secrets.rotateDescription' : 'secrets.description')}</Dialog.Description>
    </Dialog.Header>
    <form onsubmit={confirm} class="grid min-w-0 gap-5 pt-2 [&>*]:min-w-0">
      {#if editing}
        <div class="flex min-w-0 items-center justify-between gap-3 rounded-item bg-muted/60 px-3 py-2 text-xs">
          <span class="shrink-0 text-muted-foreground">{$t('secrets.currentValue')}</span>
          <span class="min-w-0 truncate"><span class="font-mono text-foreground">{editing.masked_preview}</span></span>
        </div>
      {:else}
        <div class="grid gap-2">
          <Label for={id+'-label'}>{$t('secrets.label')}</Label>
          <Input id={id+'-label'} bind:value={label} autocomplete="off" required readonly={saving} placeholder="GITHUB_TOKEN" class="font-mono" aria-invalid={showLabelError} aria-describedby={showLabelError ? id+'-label-error' : undefined} />
          {#if showLabelError}
            <p id={id+'-label-error'} class="text-xs text-destructive">{$t('secrets.labelLimit')}</p>
          {/if}
          {#if existingName}
            <p role="status" class="flex items-start gap-1.5 text-xs text-warning"><WarningCircleIcon class="mt-px size-3.5 shrink-0" weight="fill" /><span class="wrap-anywhere">{$t('secrets.duplicate', {name: existingName})}</span></p>
          {/if}
        </div>
      {/if}
      <div class="grid gap-2">
        <div class="flex h-4 items-center justify-between">
          <Label for={id}>{$t(editing ? 'secrets.newValue' : 'secrets.value')}</Label>
          <Button type="button" size="xs" variant="ghost" class="text-muted-foreground aria-pressed:bg-muted aria-pressed:text-foreground" aria-pressed={multiline} disabled={multiline && /[\r\n]/.test(value)} onclick={() => multiline = !multiline}><TextAlignLeftIcon data-icon="inline-start" />{$t('secrets.multiline')}</Button>
        </div>
        <div class="relative min-w-0">
          {#if multiline}
            <Textarea bind:ref={field} readonly={saving} id={id} value={value} oninput={e => editMultiline(e.currentTarget)} onpaste={paste} {...protections} class={['w-full min-h-24 max-h-36 resize-none overflow-auto pr-10 font-mono text-xs', !visible && '[-webkit-text-security:disc]']} />
          {:else}
            <Input id={id} readonly={saving} type={visible ? 'text' : 'password'} bind:value onpaste={paste} {...protections} class="pr-10 font-mono" />
          {/if}
          <Button type="button" size="icon-sm" variant="ghost" class={["absolute right-1 text-muted-foreground", multiline ? "top-1" : "top-1/2 -translate-y-1/2"]} aria-label={$t(visible ? 'secrets.hide' : 'secrets.show')} aria-pressed={visible} onclick={() => visible = !visible}>{#if visible}<EyeSlashIcon />{:else}<EyeIcon />{/if}</Button>
        </div>
        {#if value && !validValue}<p class="text-xs text-destructive">{$t('secrets.sizeLimit')}</p>{:else}<p class="text-xs text-muted-foreground">{$t('secrets.valueHint')}</p>{/if}
      </div>
      {#if error}<p role="alert" class="wrap-anywhere text-sm text-destructive">{error}</p>{/if}
      <Dialog.Footer class="mx-0 mb-0 mt-1 border-0 bg-transparent p-0"><Button type="button" variant="outline" disabled={saving} onclick={dismiss}>{$t(suggestion ? 'secrets.keepText' : 'common.cancel')}</Button><Button type="submit" disabled={!validValue || !validLabel || saving || loading}>{$t(editing || existingName ? 'secrets.rotate' : 'common.save')}</Button></Dialog.Footer>
    </form>
  </ResponsiveDialog>
</Dialog.Root>
