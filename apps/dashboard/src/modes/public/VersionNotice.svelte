<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { createCopyFeedback } from '$lib/copyFeedback.svelte'
  import { PersistedState, scopedKey, textSerializer } from '$lib/storage'
  import type { HostDevice } from '../../device/hostContext'
  import { dashboardVersion, versionNotice } from './deviceVersion'

  let { device }: { device: HostDevice } = $props()
  const notice = $derived(versionNotice(device.version))
  const ignored = $derived(new PersistedState(scopedKey('pontia.ignoredVersion', device.id, dashboardVersion), null, textSerializer))
  const feedback = createCopyFeedback()
</script>

{#if notice === 'refresh' || (notice === 'update' && !ignored.current)}
  <div role="status" class="flex flex-wrap items-center gap-x-3 gap-y-2 border-b border-border bg-muted px-4 py-2 text-sm">
    <span class="grow">{$t(notice === 'refresh' ? 'version.refresh' : 'version.update')}</span>
    {#if notice === 'refresh'}
      <Button variant="outline" size="sm" onclick={() => window.location.reload()}>{$t('version.reload')}</Button>
    {:else}
      <Button variant="outline" size="sm" onclick={() => feedback.copy('pontia update')}>{$t(feedback.confirmed ? 'common.copied' : 'version.copy')}</Button>
      <Button variant="ghost" size="sm" onclick={() => ignored.current = '1'}>{$t('version.dismiss')}</Button>
    {/if}
  </div>
{/if}
