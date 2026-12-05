<script lang="ts">
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { useCowork } from './context'

  const { summary } = useCowork()
  const unread = $derived(summary.totalUnreadAttentionCount > 0)
  const label = $derived(unread ? 'Team · Unread mentions' : 'Team')
</script>

<Sidebar.MenuItem>
  <Sidebar.MenuButton class="relative h-9 px-3 text-13" tooltipContent={label}>
    {#snippet child({ props })}
      <a {...props} href={summary.teams[0] ? '/teams/' + summary.teams[0].slug : '/teams'} aria-label={label}>
        <UsersThreeIcon /><span>Team</span>
        {#if unread}
          <span role="img" aria-label="Unread" class="ml-auto size-[7px] shrink-0 rounded-chip bg-primary group-data-[collapsible=icon]:absolute group-data-[collapsible=icon]:right-1 group-data-[collapsible=icon]:top-1"></span>
        {/if}
      </a>
    {/snippet}
  </Sidebar.MenuButton>
</Sidebar.MenuItem>
