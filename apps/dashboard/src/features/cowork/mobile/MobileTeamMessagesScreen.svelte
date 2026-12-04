<script module lang="ts">
  // A touch drag can end on the same button and still produce a browser click.
  export function requireTap(node: HTMLElement) {
    const listeners = new AbortController()
    const options = { capture: true, signal: listeners.signal }
    let start: PointerEvent | undefined
    let dragged = false

    node.addEventListener(
      'pointerdown',
      (event) => {
        start = event
        dragged = false
      },
      options,
    )
    function checkDistance(event: PointerEvent) {
      if (
        start &&
        start.pointerId === event.pointerId &&
        Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) > 10
      ) {
        dragged = true
      }
    }
    node.addEventListener('pointermove', checkDistance, options)
    node.addEventListener('pointerup', checkDistance, options)
    node.addEventListener(
      'click',
      (event) => {
        if (dragged && event.detail > 0) {
          event.preventDefault()
          event.stopImmediatePropagation()
        }
      },
      options,
    )
    return () => listeners.abort()
  }
</script>

<script lang="ts">
  import { emptyState } from '../CoworkPresentation.svelte'
  import { toast } from 'svelte-sonner'
  import { useDashboardHost } from '../../../device/hostContext'
  import { useCowork } from '../context'
  import TeamMessageTabs from '../TeamMessageTabs.svelte'
  import DeliveryCard from '../DeliveryCard.svelte'
  import type { Team, InboxItem } from '../types'

  let {
    team,
    preview = false,
    openChannel,
  }: { team: Team; preview?: boolean; openChannel: (id: string, name: string) => void } = $props()
  const access = useCowork()
  const host = useDashboardHost()
  const pending = $derived(access.summary.pendingItems.filter((item) => item.team_id === team.id))
  const items = $derived(
    preview ? pending.toSorted((a, b) => b.created_at.localeCompare(a.created_at)).slice(0, 1) : pending,
  )
  const attention = $derived(access.summary.attentionItems.filter((item) => item.team_id === team.id))
  let busy = $state(false)
  async function act(item: InboxItem, deliver: boolean) {
    if (busy) return
    busy = true
    try {
      if (deliver) await access.deliver(host, item, { ...item, close_reason: null })
      else await access.cowork('/teams/' + team.id + '/requests/' + item.request_id + '/dismiss', {})
    } catch (error) {
      toast.error(String(error))
    } finally {
      await access.summary.refresh()
      busy = false
    }
  }
</script>

{#snippet deliveries()}
  {#each items as item (item.request_id)}
    {@const device = host.devices.find((d) => d.id === item.target_device_id)}
    <DeliveryCard
      {item}
      teamName={team.name}
      deviceName={device?.name ?? item.target_device_id}
      online={device?.state === 'online'}
      mobile={true}
      {busy}
      onDeliver={(item) => act(item, true)}
      onDismiss={(item) => act(item, false)}
    />
  {:else}{#if preview}<p class="text-sm text-muted-foreground">
        No pending messages
      </p>{:else}{@render emptyState('No pending messages')}{/if}{/each}
{/snippet}

{#snippet mentions()}
  {#each attention as row (row.id)}
    <button class="mobile-row text-left" onclick={() => openChannel(row.channel_id, row.channel_name)}>
      <span>
        <strong>{row.actor_display_name}</strong> · {row.channel_name}<small class="block">
          {row.preview_text}
        </small>
      </span>
    </button>
  {:else}{@render emptyState('No notifications')}{/each}
{/snippet}

<section class="grid gap-2" {@attach requireTap}>
  {#if preview}
    <h2 class="font-semibold">Team Messages</h2>
    {@render deliveries()}
  {:else}
    <TeamMessageTabs pendingCount={pending.length} mentionCount={attention.length} {deliveries} {mentions} />
  {/if}
</section>
