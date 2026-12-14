<script lang="ts">
  import { page } from '$app/state'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import BotEntryPage from '../../../pages/BotEntryPage.svelte'
</script>

<!-- MobileFrame keeps the list mounted underneath the chat. -->
{#if !isMobileShell() || page.url.searchParams.get('view') !== 'list'}
  <BotEntryPage />
{/if}
