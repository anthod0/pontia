<script lang="ts">
  import { isAbortError } from '../../api/errors'
  import { provideEnglish } from '$lib/i18n/context'
  import ArrowUpRightIcon from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import * as Item from '$lib/components/ui/item'
  import { Badge } from '$lib/components/ui/badge'
  import * as Avatar from '$lib/components/ui/avatar'
  import { Button } from '$lib/components/ui/button'
  import { SvelteSet } from 'svelte/reactivity'
  import { toast } from 'svelte-sonner'
  import TrayIcon from 'phosphor-svelte/lib/TrayIcon'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { emptyState } from './CoworkPresentation.svelte'
  import { formatRelativeTime } from '$lib/format'
  import { navigate } from '$lib/navigation'
  import { useDashboardHost } from '../../device/hostContext'
  import { useCowork } from './context'
  import TeamMessageTabs from './TeamMessageTabs.svelte'
  import DeliveryCard from './DeliveryCard.svelte'
  import type { InboxItem } from './types'

  let { currentDeviceId, currentBotId }: { currentDeviceId?: string; currentBotId?: string } = $props()
  provideEnglish()
  const host = useDashboardHost()
  const { summary, deliver, api } = useCowork()
  const busy = new SvelteSet<string>()
  const removed = new SvelteSet<string>()
  let filter = $state('all')
  const team = $derived(summary.teams.find((team) => team.id === filter))
  const inboxUrl = $derived(team ? '/teams/' + encodeURIComponent(team.slug) : '/teams')
  function current(item: InboxItem) {
    return (
      currentBotId === item.target_local_bot_id &&
      (!currentDeviceId || currentDeviceId === item.target_device_id)
    )
  }
  const pending = $derived(
    summary.pendingItems
      .filter((item) => (!team || item.team_id === team.id) && !removed.has(item.request_id))
      .sort((a, b) => Number(current(b)) - Number(current(a))),
  )
  const attention = $derived(summary.attentionItems.filter((item) => !team || item.team_id === team.id))

  async function act(item: InboxItem, send: boolean) {
    if (busy.has(item.request_id)) return
    busy.add(item.request_id)
    try {
      if (send) {
        const device = host.devices.find((d) => d.id === item.target_device_id)
        const message = await deliver(host, item, { ...item, close_reason: null })
        toast.success(`Sent to ${item.target_bot_name}`, {
          action: device && {
            label: 'View',
            onClick: () =>
              void navigate(
                '/bots/' + encodeURIComponent(item.target_local_bot_id),
                { message },
                { scope: '/' + device.handle },
              ),
          },
        })
      } else {
        await api.resolveRequest(item.team_id, item.request_id, 'dismiss')
      }
      removed.add(item.request_id)
      await summary.refresh()
    } catch (error) {
      if (!isAbortError(error)) toast.error(error instanceof Error ? error.message : String(error))
    } finally {
      busy.delete(item.request_id)
    }
  }
</script>

<div class="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-contain p-3 text-sm">
  <div class="flex items-center justify-between gap-2">
    <ResponsiveSelect
      bind:value={filter}
      label="Filter by team"
      align="start"
      options={[{ id: 'all', name: 'All teams' }, ...summary.teams]}
      keyOf={(t) => t.id}
      labelOf={(t) => t.name}
    >
      {#snippet trigger()}{team?.name ?? 'All teams'}{/snippet}
      {#snippet option(t)}{t.name}{/snippet}
    </ResponsiveSelect>
    <Button variant="link" size="sm" href="/teams">Open team page <ArrowUpRightIcon /></Button>
  </div>
  <TeamMessageTabs pendingCount={pending.length} mentionCount={attention.length}>
    {#snippet deliveries()}
      <small class="text-muted-foreground">Confirm to send to your bot</small>
      {#each pending.slice(0, 5) as item (item.request_id)}
        {@const device = host.devices.find((d) => d.id === item.target_device_id)}
        <DeliveryCard
          {item}
          teamName={summary.teams.find((t) => t.id === item.team_id)?.name ?? ''}
          deviceName={device?.name ?? item.target_device_id}
          online={device?.state === 'online'}
          currentBot={current(item)}
          busy={busy.has(item.request_id)}
          onDeliver={(item) => act(item, true)}
          onDismiss={(item) => act(item, false)}
        />
      {:else}
        {#snippet tray()}<TrayIcon size={24} />{/snippet}
        {@render emptyState('No pending messages', 'Requests from teammates to your bots appear here.', tray)}
      {/each}
      {#if pending.length > 5}<Button href={inboxUrl} variant="link">
          View {pending.length - 5} more on the team page
        </Button>{/if}
    {/snippet}
    {#snippet mentions()}
      <small class="text-muted-foreground">Open a message on the team page</small>
      {#each attention as item (item.id)}
        {@const origin = summary.teams.find((t) => t.id === item.team_id)}
        {#if origin}
          <Item.Root size="sm">
            {#snippet child({ props })}<a
                {...props}
                href={`/teams/${encodeURIComponent(origin.slug)}/c/${encodeURIComponent(item.channel_id)}#message-${encodeURIComponent(item.message_id)}`}
              >
                <Item.Media>
                  <Avatar.Root class="size-6">
                    <Avatar.Fallback>{item.actor_display_name.slice(0, 1)}</Avatar.Fallback>
                  </Avatar.Root>
                </Item.Media>
                <Item.Content>
                  <div class="text-xs text-muted-foreground">
                    <strong>{item.actor_display_name}</strong>
                    {item.attention_kind === 'dm' ? 'sent you a direct message' : 'mentioned you'} in {origin.name}
                    · #{item.channel_name} · {formatRelativeTime(item.created_at, 'en')}
                    {#if item.unread_count > 0}<span
                        aria-label="Unread"
                        role="img"
                        class="inline-block size-[7px] rounded-chip bg-primary"
                      ></span>{/if}
                  </div>
                  <p class="whitespace-pre-wrap break-words">
                    {#if item.attention_kind === 'mention'}<Badge variant="warning">@you</Badge>
                    {/if}{item.preview_text}
                  </p>
                </Item.Content><Item.Actions><ArrowUpRightIcon size={16} /></Item.Actions>
              </a>{/snippet}
          </Item.Root>
        {/if}
      {:else}{@render emptyState('No notifications')}{/each}
    {/snippet}
  </TeamMessageTabs>
</div>
