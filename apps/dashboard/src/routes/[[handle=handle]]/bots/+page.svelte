<script lang="ts">
  import { page } from '$app/state'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import DesktopBots from '../../../views/desktop/bots/DesktopBots.svelte'
  import BotEntryPage from '../../../pages/BotEntryPage.svelte'
</script>

<!-- MobileFrame keeps the list mounted underneath the chat. -->
{#if !isMobileShell()}
  <DesktopBots />
{:else if page.url.searchParams.get('view') !== 'list'}
  <BotEntryPage />
{/if}
