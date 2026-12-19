<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'

  let { login, submit, dismiss }: {
    login: { serverId: string, state: string, authorization_url: string }
    submit: (id: string, body: { state: string, callback_url: string }) => Promise<unknown>
    dismiss: () => void
  } = $props()

  let value = $state('')
  let busy = $state(false)
  let error = $state('')

  async function finish(event: SubmitEvent) {
    event.preventDefault()
    if (busy || !value.trim()) return
    busy = true
    error = ''
    try {
      await submit(login.serverId, { state: login.state, callback_url: value.trim() })
      dismiss()
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<Dialog.Root open onOpenChange={(open) => { if (!open) dismiss() }}>
  <ResponsiveDialog mode="sheet" {dismiss} class="sm:max-w-md">
    <Dialog.Header>
      <Dialog.Title>{$t('mcp.pasteTitle')}</Dialog.Title>
      <Dialog.Description>{$t('mcp.pasteHint')}</Dialog.Description>
    </Dialog.Header>
    <Button variant="outline" href={login.authorization_url} target="_blank" rel="noopener noreferrer">{$t('mcp.login')}</Button>
    <form class="grid gap-3" onsubmit={finish}>
      <Input aria-label={$t('mcp.pasteTitle')} bind:value inputmode="url" autocomplete="off" spellcheck={false} disabled={busy} />
      {#if error}<p role="alert" class="text-sm wrap-anywhere text-destructive">{$t('mcp.pasteRetry')} {error}</p>{/if}
      <Button type="submit" disabled={busy || !value.trim()}>{$t('common.confirm')}</Button>
    </form>
  </ResponsiveDialog>
</Dialog.Root>
