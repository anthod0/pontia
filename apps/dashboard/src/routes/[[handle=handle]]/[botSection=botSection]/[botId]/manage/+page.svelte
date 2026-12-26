<script lang="ts">
  import { page } from '$app/state'
  import BotManagement from '../../../../../pages/BotManagement.svelte'
</script>

{#key page.params.botId}
  <BotManagement botId={page.params.botId!} />
{/key}
