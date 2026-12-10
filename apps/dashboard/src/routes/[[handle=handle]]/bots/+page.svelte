<script lang="ts">
  import { page } from '$app/state'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import BotEntryPage from '../../../pages/BotEntryPage.svelte'
  import MobileBotsPage from '../../../views/mobile/MobileBotsPage.svelte'
</script>

{#if isMobileShell() && page.url.searchParams.get('view') === 'list'}
  <MobileBotsPage />
{:else}
  <BotEntryPage />
{/if}
