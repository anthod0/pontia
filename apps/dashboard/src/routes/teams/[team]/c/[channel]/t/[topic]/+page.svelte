<script lang="ts">
  import { page } from '$app/state'
  import TeamWorkspace from '../../../../../../../features/cowork/TeamWorkspace.svelte'
</script>

{#key page.params.team}<TeamWorkspace slug={page.params.team} channelId={page.params.channel} topicId={page.params.topic} />{/key}
