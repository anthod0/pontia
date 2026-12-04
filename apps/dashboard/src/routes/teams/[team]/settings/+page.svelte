<script lang="ts">
  import { page } from '$app/state'
  import TeamWorkspace from '../../../../features/cowork/TeamWorkspace.svelte'
</script>

{#key page.params.team}
  <TeamWorkspace settings slug={page.params.team} />
{/key}
