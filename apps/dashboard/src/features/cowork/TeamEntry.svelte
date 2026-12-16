<script lang="ts">
  import { page } from '$app/state'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { useCowork } from './context'

  const { summary } = useCowork()
</script>

<Sidebar.MenuItem>
  <Sidebar.MenuButton
    class="h-9 text-13"
    tooltipContent="Team"
    isActive={page.url.pathname.split('/')[1] === 'teams'}
  >
    {#snippet child({ props })}
      <a {...props} href={summary.teams[0] ? '/teams/' + summary.teams[0].slug : '/teams'} aria-label="Team">
        <UsersThreeIcon /><span>Team</span>
      </a>
    {/snippet}
  </Sidebar.MenuButton>
</Sidebar.MenuItem>
