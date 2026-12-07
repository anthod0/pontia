<script lang="ts">
  import { page } from '$app/state'
  import TeamWorkspace from '../../../features/cowork/TeamWorkspace.svelte'
  let { children } = $props()
</script>

{#key page.params.team}
  <TeamWorkspace slug={page.params.team} channelId={page.params.channel} topicId={page.params.topic}
    settings={page.route.id === '/teams/[team]/settings'} newTopic={page.route.id === '/teams/[team]/c/[channel]/t/new'} />
{/key}
{@render children()}
