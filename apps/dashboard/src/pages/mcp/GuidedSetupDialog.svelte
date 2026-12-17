<script lang="ts">
  import { Checkbox } from '$lib/components/ui/checkbox'
  import CallbackUrl from './CallbackUrl.svelte'
  import PresetMonogram from '$lib/components/catalog/PresetMonogram.svelte'
  import { base } from '$app/paths'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import { Input } from '$lib/components/ui/input'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import type { GuidedCard, loadCatalog } from './catalog'
  import type { McpServerInput } from '../../api/types'

  let { preset, copy, busy, login, save, dismiss }: {
    preset: GuidedCard
    copy: Awaited<ReturnType<typeof loadCatalog>>['guided']
    busy: boolean
    login: (oauth: { client_id: string; client_secret: string }) => void
    save: (fields: Pick<McpServerInput, 'headers' | 'query_secrets'>) => Promise<string>
    dismiss: () => void
  } = $props()

  const keyInstructions: Record<string, string | undefined> = $derived(copy.keyInstructions)
  const instructions: Record<string, string | undefined> = $derived(copy.tokens.instructions)
  const instruction = $derived(instructions[preset.name])
  const fields = $derived(instruction ? copy.tokens : copy)

  let error = $state('')
  let clientId = $state('')
  let tenant = $state(false)
  let secret = $state('')
  const ready = $derived(!busy && secret.trim() && (!('instructions' in preset.setup) || clientId.trim()))
  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!ready) return
    if ('instructions' in preset.setup) {
      login({ client_id: clientId.trim(), client_secret: secret.trim() })
      dismiss()
      return
    }
    const setup = preset.setup
    error = await save('query' in setup
      ? { query_secrets: { [setup.query]: { kind: 'secret', value: secret.trim() } } }
      : { headers: { [tenant && setup.tenantHeader ? setup.tenantHeader : setup.header]: { kind: 'secret', value: setup.prefix + secret.trim() } } })
    if (!error) dismiss()
  }
</script>

<Dialog.Root open onOpenChange={(open) => { if (!open && !busy) dismiss() }}>
  <ResponsiveDialog mode="sheet" {dismiss} class="sm:max-w-md">
    <Dialog.Header>
      <Dialog.Title class="flex items-center gap-2">
        {#if typeof preset.icon === 'string'}
          <img class="size-6" src={`${base}/mcp-icons/${preset.name}.svg`} alt="" />
        {:else}
          <PresetMonogram icon={preset.icon} small />
        {/if}
        {copy.title.replace('{name}', preset.title)}
      </Dialog.Title>
      <Dialog.Description>
        {#if 'instructions' in preset.setup}
          {copy[preset.setup.instructions]}
        {/if}
        <a class="inline-flex items-center gap-1 font-medium text-primary underline-offset-4 hover:underline"
          href={preset.setup.keyUrl} target="_blank" rel="noopener noreferrer">
          {'instructions' in preset.setup ? preset.title : instruction ?? copy.getKey.replace('{name}', preset.title)} <ArrowSquareOutIcon class="size-4" />
        </a>
      </Dialog.Description>
    </Dialog.Header>
    <form class="grid gap-4" onsubmit={submit}>
      {#if 'instructions' in preset.setup}
        <CallbackUrl />
        <div class="grid gap-2">
          <label for="mcp-client-id" class="text-sm font-medium">{copy.clientId}</label>
          <Input id="mcp-client-id" autocomplete="off" required disabled={busy} bind:value={clientId} />
        </div>
      {/if}
      <div class="grid gap-2">
        {#if keyInstructions[preset.name]}<p class="text-sm">{keyInstructions[preset.name]}</p>{/if}
        {#if 'tenantHeader' in preset.setup}
          <label class="flex items-center gap-2 text-sm">
            <Checkbox bind:checked={tenant} disabled={busy} />
            {copy.tenantToken}
          </label>
        {/if}
        <label for="mcp-key" class="text-sm font-medium">{'instructions' in preset.setup ? copy.clientSecret : fields.label}</label>
        <Input id="mcp-key" type="password" autocomplete="off" required disabled={busy} bind:value={secret} />
        <p class="text-xs text-muted-foreground">{fields.privacy}</p>
      </div>
      {#if error}<p role="alert" class="text-sm text-destructive">{error}</p>{/if}
      <Dialog.Footer>
        <Button type="submit" disabled={!ready}>{$t('mcp.connect')}</Button>
      </Dialog.Footer>
    </form>
  </ResponsiveDialog>
</Dialog.Root>
