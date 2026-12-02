<script lang="ts">
  import type { Snippet } from 'svelte';
  import DashboardModeLayout from '$dashboard-mode/DashboardModeLayout.svelte';
  import DashboardEntryPage from '../../pages/DashboardEntryPage.svelte'

  let { data, children }: { data: { handle?: string; deviceEntry?: boolean }; children: Snippet } = $props();
</script>

{#if import.meta.env.VITE_DASHBOARD_MODE !== 'public'}
  <DashboardModeLayout handle={data.handle}>{@render children()}</DashboardModeLayout>
{:else if data.deviceEntry}<DashboardEntryPage routeScope={'/' + data.handle} />{:else}{@render children()}{/if}
