<script lang="ts">
  import { useDeviceRuntime } from '../../device/context'
  import { t } from '$lib/i18n'
  const query = useDeviceRuntime().sessionOverview.createSessionOverviewQuery()
  const count = $derived(query.data?.pages[0]?.groups.active?.sessions.filter(s => s.state === 'waiting_for_interaction').length)
</script>
{#if count}<span class="shrink-0 whitespace-nowrap text-xs text-interrupted">● {$t('devices.pending', {count})}</span>{/if}
