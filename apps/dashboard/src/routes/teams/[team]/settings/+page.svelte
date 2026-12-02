<script lang="ts">
  import { page } from '$app/state'
  import TeamSettings from '../../../../features/cowork/TeamSettings.svelte'
</script>

{#key page.params.team}
  <TeamSettings slug={page.params.team} />
{/key}
