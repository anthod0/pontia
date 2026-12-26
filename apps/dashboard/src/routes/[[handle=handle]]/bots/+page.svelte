<script lang="ts">
  import { page } from '$app/state'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import BotManagement from '../../../pages/BotManagement.svelte'
</script>

{#if !isMobileShell() || page.url.searchParams.get('view') !== 'list'}
  <BotManagement />
{/if}
