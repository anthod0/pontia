<script lang="ts">
  import { page } from '$app/state'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { useCowork } from './context'

  const { summary } = useCowork()
  const sidebar = Sidebar.useSidebar()
</script>

<Sidebar.MenuItem class="ml-auto group-data-[collapsible=icon]:ml-0">
  <Sidebar.MenuButton
    class="size-8"
    tooltipContent="Team"
    tooltipContentProps={{ hidden: false, side: sidebar.open ? 'top' : 'right' }}
    isActive={page.url.pathname.split('/')[1] === 'teams'}
  >
    {#snippet child({ props })}
      <a {...props} href={summary.teams[0] ? '/teams/' + summary.teams[0].slug : '/teams'} aria-label="Team">
        <UsersThreeIcon />
      </a>
    {/snippet}
  </Sidebar.MenuButton>
</Sidebar.MenuItem>
