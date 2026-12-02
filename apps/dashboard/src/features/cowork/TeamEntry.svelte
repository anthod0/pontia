<script lang="ts">
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { useCowork } from './context'

  const { summary } = useCowork()
  const count = $derived(summary.totalPendingCount)
  const unread = $derived(summary.totalUnreadAttentionCount > 0)
  const label = $derived(count > 0 ? `团队 · ${count} 条待投递` : unread ? '团队 · 有未读 @提醒' : '团队')
</script>

<Sidebar.MenuItem>
  <Sidebar.MenuButton class="relative h-9 px-3 text-13" tooltipContent={label}>
    {#snippet child({ props })}
      <a {...props} href="/teams" aria-label={label}>
        <UsersThreeIcon /><span>团队</span>
        {#if count > 0}
          <span class="ml-auto rounded-chip bg-warning/15 px-2 text-xs text-warning group-data-[collapsible=icon]:absolute group-data-[collapsible=icon]:right-1 group-data-[collapsible=icon]:top-1 group-data-[collapsible=icon]:size-[7px] group-data-[collapsible=icon]:bg-warning group-data-[collapsible=icon]:p-0"><span class="group-data-[collapsible=icon]:hidden">{count}</span></span>
        {:else if unread}
          <span role="img" aria-label="未读" class="ml-auto size-[7px] shrink-0 rounded-chip bg-primary group-data-[collapsible=icon]:absolute group-data-[collapsible=icon]:right-1 group-data-[collapsible=icon]:top-1"></span>
        {/if}
      </a>
    {/snippet}
  </Sidebar.MenuButton>
</Sidebar.MenuItem>
