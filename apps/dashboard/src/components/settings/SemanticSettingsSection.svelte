<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import { toast } from 'svelte-sonner'
  import { number, t } from '$lib/i18n'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import * as Item from '$lib/components/ui/item'
  import { Progress } from '$lib/components/ui/progress'
  import { Switch } from '$lib/components/ui/switch'
  import type { DeviceRuntime } from '../../device/runtime'

  let { device, online }: { device: DeviceRuntime; online: boolean } = $props()
  const query = createQuery(() => ({
    queryKey: device.memoryQueries.memoryKeys.semantic,
    queryFn: ({ signal }) => device.api.getSemanticStatus(signal),
    enabled: online,
  }), () => device.queryClient)
  const status = $derived(query.data)
  let busy = $state(false)
  let pending = $state<boolean>()
  let confirming = $state(false)

  async function update(action: () => Promise<unknown>, enabled?: boolean) {
    if (busy || !online) return
    busy = true
    pending = enabled
    try {
      await action()
    } catch {
      toast.error($t('semantic.updateFailed'))
    } finally {
      await query.refetch()
      pending = undefined
      busy = false
    }
  }

  function toggle(enabled: boolean) {
    return update(() => device.api.patchSystemSettings({ semantic_search: { enabled } }), enabled)
  }
</script>

<section class="space-y-4 text-sm" aria-labelledby="semantic-title">
  <h2 id="semantic-title" class="font-semibold text-heading">{$t('semantic.title')}</h2>
  <Item.Root class="px-0" size="sm">
    <Item.Content>
      <Item.Title><label for="enable-semantic">{$t('semantic.enable')}</label></Item.Title>
      <Item.Description id="semantic-description" class="line-clamp-none">
        {$t('semantic.description')}
        <a href="https://ai.google.dev/gemma/terms" target="_blank" rel="noopener noreferrer">Gemma Terms of Use</a>
      </Item.Description>
    </Item.Content>
    <Item.Actions>
      <Switch id="enable-semantic" aria-describedby="semantic-description"
        disabled={!online || busy || !status || query.isError}
        bind:checked={() => pending ?? status?.enabled ?? false, toggle} />
    </Item.Actions>
  </Item.Root>

  {#if !online}
    <p class="text-muted-foreground">{$t('teamSettings.offline')}</p>
  {:else if query.isError}
    <div class="flex items-center justify-between gap-3">
      <span role="alert">{$t('semantic.loadFailed')}</span>
      <Button size="sm" variant="outline" onclick={() => query.refetch()}>{$t('common.retry')}</Button>
    </div>
  {:else if status}
    {@const { assets, backfill } = status}
    {@const active = backfill.status === 'idle' || backfill.status === 'completed' ? null : backfill.status}
    {@const bytes = status.asset_bytes + status.vector_bytes}
    {@const degraded = status.enabled && (assets.state === 'failed' || status.last_error)}
    <div class="space-y-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span role="status" class={degraded ? 'text-destructive' : 'text-heading'}>
          {$t(degraded ? 'semantic.degraded' : `semantic.${assets.state}`)}
          {#if assets.state === 'downloading' && assets.total_bytes}
            {$number(assets.downloaded_bytes / assets.total_bytes, { style: 'percent' })}
          {/if}
        </span>
        <span class="text-muted-foreground">{$t('semantic.disk', { size: $number(bytes / 1e6, { maximumFractionDigits: 2 }) })}</span>
      </div>
      {#if assets.state === 'downloading'}
        <Progress aria-label={$t('semantic.downloading')} value={assets.total_bytes ? assets.downloaded_bytes : null} max={assets.total_bytes || 100} />
      {/if}
      {#if degraded && status.last_error}
        <p class="break-words text-muted-foreground">{status.last_error}</p>
      {/if}
      {#if assets.state === 'failed'}
        <Button size="sm" variant="outline" disabled={busy} onclick={() => toggle(true)}>{$t('common.retry')}</Button>
      {/if}
    </div>
    <div class="space-y-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-muted-foreground">{$t('semantic.counts', { indexed: status.indexed, unindexed: status.unindexed })}</span>
        <div class="flex gap-2">
          {#if active}
            {@const action = backfill.status === 'running' ? 'pause' : 'resume'}
            <Button size="sm" variant="outline" disabled={busy || !status.enabled} onclick={() => update(() => device.api.backfillMemories(action))}>{$t(`semantic.${action}`)}</Button>
            <Button size="sm" variant="ghost" disabled={busy} onclick={() => update(() => device.api.backfillMemories('cancel'))}>{$t('common.cancel')}</Button>
          {:else if status.enabled && status.unindexed}
            <Button size="sm" variant="outline" disabled={busy || assets.state !== 'ready'} onclick={() => update(() => device.api.backfillMemories('start'))}>{$t('semantic.start')}</Button>
          {/if}
        </div>
      </div>
      {#if active}
        <div class="flex justify-between gap-2 text-muted-foreground">
          <span>{$t(`semantic.backfill.${active}`)}</span>
          <span class="tabular-nums">{backfill.processed} / {backfill.total}</span>
        </div>
        <Progress aria-label={$t('semantic.start')} value={backfill.processed} max={backfill.total || 1} />
      {/if}
    </div>
    {#if bytes > 0}
      <AlertDialog.Root bind:open={confirming}>
        <AlertDialog.Trigger class={buttonVariants({ variant: 'outline', size: 'sm' })} disabled={busy}>{$t('semantic.purge')}</AlertDialog.Trigger>
        <AlertDialog.Content>
          <AlertDialog.Header>
            <AlertDialog.Title>{$t('semantic.purge')}</AlertDialog.Title>
            <AlertDialog.Description>{$t('semantic.confirm')}</AlertDialog.Description>
          </AlertDialog.Header>
          <AlertDialog.Footer>
            <AlertDialog.Cancel>{$t('common.cancel')}</AlertDialog.Cancel>
            <AlertDialog.Action variant="destructive" onclick={() => {
              confirming = false
              void update(() => device.api.purgeSemanticSearch())
            }}>{$t('semantic.purge')}</AlertDialog.Action>
          </AlertDialog.Footer>
        </AlertDialog.Content>
      </AlertDialog.Root>
    {/if}
  {/if}
</section>
