<script lang="ts">
  import AboutLinks from './AboutLinks.svelte'
  import ArrowCircleUpIcon from 'phosphor-svelte/lib/ArrowCircleUpIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import * as Alert from '$lib/components/ui/alert'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import { useDashboardHost } from '../../device/hostContext'

  let { list = false }: { list?: boolean } = $props()
  const host = useDashboardHost()
  const update = $derived(host.activeDevice?.update)
  const dashboardVersion = import.meta.env.VITE_PONTIA_VERSION
</script>

<dl class="space-y-2 text-sm" class:px-3={list}>
  <div class="flex items-center justify-between gap-3">
    <dt>Dashboard</dt>
    <dd class="font-mono text-muted-foreground">{dashboardVersion}</dd>
  </div>
  {#if host.mode === 'public'}
    <div class="flex items-center justify-between gap-3">
      <dt>pontiad</dt>
      <dd class="font-mono text-muted-foreground">{update?.version || '—'}</dd>
    </div>
  {/if}
</dl>
<div class="space-y-3">
  {#if update?.pendingTarget || update?.canUpdate}
    <Alert.Root role="status" class="items-center gap-x-3 rounded-panel border-primary/25 bg-primary/5 px-3 py-2.5 *:[svg]:translate-y-0 *:[svg]:text-primary has-data-[slot=alert-action]:grid-cols-[auto_1fr_auto] has-data-[slot=alert-action]:pr-3">
      {#if update.pendingTarget}
        <CircleNotchIcon class="size-4 animate-spin" />
      {:else}
        <ArrowCircleUpIcon class="size-4" />
      {/if}
      <Alert.Title class="text-heading">{update.pendingTarget ? $t('about.updating', { target: update.pendingTarget }) : $t('about.updateAvailable', { target: dashboardVersion })}</Alert.Title>
      <Alert.Description class="col-start-2 text-xs">{$t('version.reconnect')}</Alert.Description>
      {#if !update.pendingTarget}
        <Alert.Action class="static col-start-3 row-start-1 row-span-2">
          <Button size="sm" class={list ? "min-h-11" : undefined} onclick={() => { if (update) update.confirming = true }}>{$t('version.now')}</Button>
        </Alert.Action>
      {/if}
    </Alert.Root>
  {/if}
  <AboutLinks {list} version={update?.version} />
</div>
