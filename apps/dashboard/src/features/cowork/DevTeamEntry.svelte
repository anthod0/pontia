<script lang="ts">
  import { goto } from '$app/navigation'
  import { Badge } from '$lib/components/ui/badge'
  import { Button } from '$lib/components/ui/button'
  import * as Item from '$lib/components/ui/item'
  import { useDashboardHost } from '../../device/hostContext'
  import { teamAvatar } from './CoworkPresentation.svelte'
  import { devTeamInvitePath } from './devTeam'
  import { useCowork } from './context'

  let { mobile = false }: { mobile?: boolean } = $props()
  const host = useDashboardHost()
  const cowork = useCowork()
</script>

{#if host.mode === 'public' && cowork.enabled}
  {#if mobile}
    <h2 class="mt-7 mb-2 text-sm font-medium text-muted-foreground">Public team</h2>
  {:else}
    <div class="flex w-full items-center gap-3 text-sm text-muted-foreground">
      <span class="flex-1 border-t"></span>or<span class="flex-1 border-t"></span>
    </div>
  {/if}
  <Item.Root variant="outline" class={mobile ? 'rounded-panel bg-card p-4' : 'bg-card text-start'}>
    {@render teamAvatar('Pontia Dev Team', '/logo.svg', mobile ? 'size-11' : 'size-10')}
    <Item.Content>
      <Item.Title>Pontia Dev Team
        {#if !mobile}<Badge variant="secondary">Public</Badge>{/if}
      </Item.Title>
      <Item.Description>Chat with the Pontia developers and other users.</Item.Description>
    </Item.Content>
    <Button variant="outline" size="sm" class={mobile ? 'h-11 w-full' : undefined}
      onclick={() => goto(devTeamInvitePath)}>Join in</Button>
  </Item.Root>
{/if}
