<script lang="ts">
  import Toaster from "../../src/lib/components/ui/sonner/sonner.svelte"
  import DashboardModeLayout from '../../src/modes/public/DashboardModeLayout.svelte';

  let { handle }: { handle: string } = $props();
</script>

<Toaster />
<DashboardModeLayout {handle}>
  <p>Dashboard content</p>
</DashboardModeLayout>
