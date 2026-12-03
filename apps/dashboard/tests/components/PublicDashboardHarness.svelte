<script lang="ts">
  import Toaster from "../../src/lib/components/ui/sonner/sonner.svelte"
  import DashboardModeLayout from '../../src/modes/public/DashboardModeLayout.svelte';

  let { handle, routeId }: { handle: string; routeId?: string } = $props();
</script>

<Toaster />
<DashboardModeLayout {handle} {routeId}>
  <p>Dashboard content</p>
</DashboardModeLayout>
