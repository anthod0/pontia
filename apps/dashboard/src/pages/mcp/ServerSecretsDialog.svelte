<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import { Input } from '$lib/components/ui/input'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import type { McpSecrets } from '../../api/types'

  let { name,slots,busy,enable,save,dismiss }: {
    name:string
    slots:{group:keyof McpSecrets;name:string}[]
    busy:boolean
    enable:boolean
    save:(values:McpSecrets,enable:boolean)=>Promise<string>
    dismiss:()=>void
  } = $props()
  let error = $state('')
  async function submit(event:SubmitEvent & {currentTarget:HTMLFormElement}) {
    event.preventDefault()
    if (busy) return
    const data=new FormData(event.currentTarget)
    const values:McpSecrets={}
    slots.forEach(({group,name},i) => {
      values[group]={...values[group],[name]:String(data.get(String(i)))}
    })
    error=await save(values,enable)
    if (!error) dismiss()
  }
</script>

<Dialog.Root open onOpenChange={(open) => { if (!open && !busy) dismiss() }}>
  <ResponsiveDialog mode="sheet" {dismiss} class="sm:max-w-md">
    <Dialog.Header>
      <Dialog.Title>{name} · {$t('mcp.fillSecrets')}</Dialog.Title>
      <Dialog.Description>{$t('mcp.vaultHint')}</Dialog.Description>
    </Dialog.Header>
    <form class="grid gap-4" onsubmit={submit}>
      {#each slots as slot,i}
        <label class="grid gap-2 text-sm font-medium">
          {slot.group === 'headers' ? 'Header' : slot.group === 'env' ? 'ENV' : 'Query'} · {slot.name}
          <Input type="password" name={String(i)} autocomplete="off" required disabled={busy}
            placeholder={slot.group === 'headers' && slot.name.toLowerCase() === 'authorization' ? 'Bearer …' : undefined}/>
        </label>
      {/each}
      {#if error}<p role="alert" class="text-sm text-destructive">{error}</p>{/if}
      <Button type="submit" disabled={busy}>{$t(enable ? 'mcp.saveEnable' : 'mcp.saveSecrets')}</Button>
    </form>
  </ResponsiveDialog>
</Dialog.Root>
