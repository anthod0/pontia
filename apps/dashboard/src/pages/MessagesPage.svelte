<script lang="ts">
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import DesktopMessagesPage from '../views/desktop/DesktopMessagesPage.svelte'
  import MobileMessagesPage from '../views/mobile/MobileMessagesPage.svelte'
</script>

{#if isMobileShell()}
  <MobileMessagesPage />
{:else}
  <DesktopMessagesPage />
{/if}
