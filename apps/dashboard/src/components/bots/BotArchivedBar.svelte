<script lang="ts">
  import { t, currentLocale } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import { useDeviceRuntime } from '../../device/context'
  import { unarchiveBot } from '../../features/bots/archiveBot'
  let { id, date }: { id: string; date: string } = $props()
  const device = useDeviceRuntime()
  let pending = $state(false)
  async function restore() {
    pending = true
    await unarchiveBot(device, id)
    pending = false
  }
</script>

<div class="m-2 flex items-center gap-3 rounded-panel border border-dashed bg-card p-3">
  <ArchiveIcon class="text-muted-foreground" />
  <div class="flex-1">
    <strong class="text-sm">{$t('trigger.bot_archived')}</strong>
    <p class="text-xs text-muted-foreground">
      {$t('bots.archivedOn', { date: new Date(date).toLocaleDateString($currentLocale) })}
    </p>
  </div>
  <Button size="sm" disabled={pending} onclick={restore}>{$t('bots.unarchive')}</Button>
</div>
