<script lang="ts">
  import { t } from '$lib/i18n'
  import { showErrorToast } from '$lib/errorToast'
  import * as Item from '$lib/components/ui/item'
  import ModelEffortPicker from '../chat/ModelEffortPicker.svelte'
  import { cn } from '$lib/utils'
  import type { AgentClientView } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { setDefaultModel } from '../../queries/modelCatalog'

  let { client, mobile }: { client: AgentClientView; mobile: boolean } = $props()
  const device = useDeviceRuntime()
  const id = $props.id()
  let saving = $state(false)

  async function change(model: string, effort?: string | null) {
    saving = true
    try {
      await setDefaultModel(device, client, model, effort)
    } catch (error) {
      showErrorToast(error)
    } finally {
      saving = false
    }
  }
</script>

<Item.Root class={cn('min-h-14 flex-nowrap gap-3 px-0 py-2.5', mobile && 'flex-col items-stretch gap-2')}>
  <Item.Content class="min-w-0 gap-0.5">
    <Item.Title class={cn('text-heading', mobile && 'text-15')}><label for={id}>{$t('clients.defaultModel')}</label></Item.Title>
    <Item.Description class={cn('line-clamp-none text-xs', mobile && 'text-13 leading-[18px]')}>{$t('clients.defaultModelDescription')}</Item.Description>
  </Item.Content>
  <div class={cn('grid min-w-0 gap-2', mobile ? 'w-full' : 'w-64 max-w-[48%]')}>
    <ModelEffortPicker {id} {client} onDefaultModelChange={change} disabled={saving} />
  </div>
</Item.Root>
