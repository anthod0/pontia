<script lang="ts">
  import Callback from '../../src/routes/[[handle=handle]]/settings/mcp/oauth/callback/+page.svelte'
  import Toaster from "../../src/lib/components/ui/sonner/sonner.svelte"
  import DashboardModeLayout from '../../src/modes/public/DashboardModeLayout.svelte';

  let { handle, routeId }: { handle: string; routeId?: string } = $props();
</script>

<Toaster />
<DashboardModeLayout {handle} {routeId}>
  {#if routeId?.endsWith("/settings/mcp/oauth/callback")}<Callback />{:else}<p>Dashboard content</p>{/if}
</DashboardModeLayout>
