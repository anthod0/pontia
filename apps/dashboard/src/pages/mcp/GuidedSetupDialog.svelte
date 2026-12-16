<script lang="ts">
  import { base } from '$app/paths'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import { Input } from '$lib/components/ui/input'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import type { GuidedCard, loadCatalog } from './catalog'
  import type { McpFieldInput } from '../../api/types'

  let { preset, copy, busy, save, dismiss }: {
    preset: GuidedCard
    copy: Awaited<ReturnType<typeof loadCatalog>>['guided']
    busy: boolean
    save: (headers: Record<string, McpFieldInput>) => Promise<string>
    dismiss: () => void
  } = $props()

  let error = $state('')
  let secret = $state('')
  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (busy || !secret.trim()) return
    const { header, prefix } = preset.setup
    error = await save({ [header]: { kind: 'secret', value: prefix + secret.trim() } })
    if (!error) dismiss()
  }
</script>

<Dialog.Root open onOpenChange={(open) => { if (!open && !busy) dismiss() }}>
  <ResponsiveDialog mode="sheet" {dismiss} class="sm:max-w-md">
    <Dialog.Header>
      <Dialog.Title class="flex items-center gap-2">
        <img class="size-6" src={`${base}/mcp-icons/${preset.name}.svg`} alt="" />
        {copy.title.replace('{name}', preset.title)}
      </Dialog.Title>
      <Dialog.Description>
        <a class="inline-flex items-center gap-1 font-medium text-primary underline-offset-4 hover:underline"
          href={preset.setup.keyUrl} target="_blank" rel="noopener noreferrer">
          {copy.getKey.replace('{name}', preset.title)} <ArrowSquareOutIcon class="size-4" />
        </a>
      </Dialog.Description>
    </Dialog.Header>
    <form class="grid gap-4" onsubmit={submit}>
      <div class="grid gap-2">
        <label for="mcp-key" class="text-sm font-medium">{copy.label}</label>
        <Input id="mcp-key" type="password" autocomplete="off" required disabled={busy} bind:value={secret} />
        <p class="text-xs text-muted-foreground">{copy.privacy}</p>
      </div>
      {#if error}<p role="alert" class="text-sm text-destructive">{error}</p>{/if}
      <Dialog.Footer>
        <Button type="submit" disabled={busy || !secret.trim()}>{$t('mcp.connect')}</Button>
      </Dialog.Footer>
    </form>
  </ResponsiveDialog>
</Dialog.Root>
