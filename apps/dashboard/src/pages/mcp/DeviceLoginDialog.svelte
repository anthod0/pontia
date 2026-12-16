<script lang="ts">
  import type { McpDeviceLogin } from '../../api/types'
  import { t } from '$lib/i18n'
  import { copyText } from '$lib/copyText'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import { toast } from 'svelte-sonner'

  let { login, poll, dismiss }: {
    login: McpDeviceLogin & { id: string, name: string }
    poll: (id: string, state: string) => Promise<{ interval: number | null }>
    dismiss: () => void
  } = $props()

  let error = $state('')
  $effect(() => {
    let stopped = false
    async function check() {
      try {
        const { interval } = await poll(login.id, login.state)
        if (stopped) return
        if (interval === null) dismiss()
        else timer = setTimeout(check, interval * 1000)
      } catch (e) {
        if (!stopped) error = e instanceof Error ? e.message : String(e)
      }
    }
    let timer = setTimeout(check, login.interval * 1000)
    return () => {
      stopped = true
      clearTimeout(timer)
    }
  })
</script>

<Dialog.Root open onOpenChange={(open) => { if (!open) dismiss() }}>
  <ResponsiveDialog mode="sheet" {dismiss} class="sm:max-w-md">
    <Dialog.Header>
      <Dialog.Title>{$t('clients.account.signInTitle', { name: login.name })}</Dialog.Title>
      <Dialog.Description>{$t('mcp.deviceCode', { name: login.name })}</Dialog.Description>
    </Dialog.Header>
    {#if error}
      <p role="alert" class="text-sm text-destructive">{error}</p>
    {:else}
      <div class="flex items-center justify-center gap-3">
        <code class="select-all text-xl tracking-widest">{login.user_code}</code>
        <Button variant="outline" size="icon" aria-label={$t('common.copy')} onclick={async () => {
          if (await copyText(login.user_code)) toast.success($t('common.copied'))
          else toast.error($t('secrets.copyFailed'))
        }}><CopyIcon /></Button>
      </div>
      <Button href={login.verification_uri} target="_blank" rel="noopener noreferrer">{$t('mcp.deviceOpen', { name: login.name })}</Button>
    {/if}
  </ResponsiveDialog>
</Dialog.Root>
