<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { showErrorToast } from '$lib/errorToast'
  import { Button } from '$lib/components/ui/button'
  import * as Item from '$lib/components/ui/item'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { cn } from '$lib/utils'
  import type { AgentClientView } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { modelCatalogQuery, setDefaultModel } from '../../queries/modelCatalog'

  let { client, mobile }: { client: AgentClientView; mobile: boolean } = $props()
  const device = useDeviceRuntime()
  const catalog = createQuery(() => modelCatalogQuery(device, client), () => device.queryClient)
  const models = $derived(catalog.data?.models ?? [])
  const current = $derived(catalog.data?.default_model ?? '')
  const selected = $derived(models.find(model => model.id === current))
  let saving = $state(false)

  async function change(model: string) {
    if (!model || model === current || saving) return
    saving = true
    try {
      await setDefaultModel(device, client, model)
    } catch (error) {
      showErrorToast(error)
    } finally {
      saving = false
    }
  }
</script>

<Item.Root class={cn('min-h-14 flex-nowrap gap-3 px-0 py-2.5', mobile && 'flex-col items-stretch gap-2')}>
  <Item.Content class="min-w-0 gap-0.5">
    <Item.Title class={cn('text-heading', mobile && 'text-15')}>{$t('clients.defaultModel')}</Item.Title>
    <Item.Description class={cn('line-clamp-none text-xs', mobile && 'text-13 leading-[18px]')}>{$t('clients.defaultModelDescription')}</Item.Description>
  </Item.Content>
  {#if catalog.isError && !catalog.data}
    <Button variant="outline" size="sm" disabled={catalog.isFetching} onclick={() => void catalog.refetch()}>{$t('common.retry')}</Button>
  {:else}
    {#key saving}
      <ResponsiveSelect label={$t('clients.defaultModel')} options={models} keyOf={model => model.id}
        labelOf={model => model.name + ' ' + model.id} value={current} onValueChange={change}
        disabled={saving || !models.length} align="end" triggerClass={mobile ? 'w-full' : 'w-52 max-w-[48%]'} contentClass="max-w-[min(24rem,90vw)]">
        {#snippet trigger()}
          <span class="truncate">{saving ? $t('common.saving') : catalog.isPending ? $t('common.loading') : selected?.name || current || (models.length ? $t('model.choose') : $t('model.empty'))}</span>
        {/snippet}
        {#snippet option(model)}
          <span class="grid min-w-0 text-left">
            <span class="truncate">{model.name}</span>
            {#if model.name !== model.id}<span class="truncate font-mono text-xs text-muted-foreground">{model.id}</span>{/if}
          </span>
        {/snippet}
      </ResponsiveSelect>
    {/key}
  {/if}
</Item.Root>
