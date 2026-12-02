<script lang="ts">
  import { onMount } from 'svelte'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { useCowork } from './context'
  import type { Team } from './types'

  const { cowork } = useCowork()
  let count = $state(0)
  onMount(() => {
    let active = true
    async function poll() {
      try {
        const { teams } = await cowork<{ teams: Team[] }>('/teams')
        if (active) count = teams.reduce((sum, team) => sum + team.pending_inbox_count, 0)
      } catch {
        if (active) count = 0
      }
      if (active) timer = setTimeout(poll, 15000)
    }
    let timer: ReturnType<typeof setTimeout>
    void poll()
    return () => {
      active = false
      clearTimeout(timer)
    }
  })
</script>

<Sidebar.MenuItem>
  <Sidebar.MenuButton class="h-9 px-3 text-13" tooltipContent={count ? `团队 · ${count} 条待投递` : '团队'}>
    {#snippet child({ props })}
      <a {...props} href="/teams">
        <UsersThreeIcon /><span>团队</span>
        {#if count}<span
            class="ml-auto rounded-full bg-warning/15 px-2 text-xs text-warning group-data-[collapsible=icon]:hidden"
          >
            {count}
          </span><i
            class="absolute right-1 top-1 hidden size-2 rounded-full bg-warning group-data-[collapsible=icon]:block"
          ></i>{/if}
      </a>
    {/snippet}
  </Sidebar.MenuButton>
</Sidebar.MenuItem>
