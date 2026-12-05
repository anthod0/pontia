<script lang="ts">
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { errorAlert, emptyState, loadingState } from '../CoworkPresentation.svelte'
  import { Badge } from '$lib/components/ui/badge'
  import { Button } from '$lib/components/ui/button'
  import { provideEnglish } from '$lib/i18n/context'
  import { onMount, tick } from 'svelte'
  import { teamPresence } from '../presence.svelte'
  import { toast } from 'svelte-sonner'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { useDashboardHost } from '../../../device/hostContext'
  import { useCowork, hasReceipt } from '../context'
  import type { Team, TeamSnapshot, ChannelMessage, InboxItem, RequestCard } from '../types'
  import { requireTap } from './MobileTeamMessagesScreen.svelte'
  import Composer from '../Composer.svelte'
  import MobileChannelScreen from './MobileChannelScreen.svelte'
  import InviteDialog from '../InviteDialog.svelte'
  import MembersPanel from '../MembersPanel.svelte'
  import FileDropZone from '../../../components/chat/FileDropZone.svelte'
  import MessageBody from '../MessageBody.svelte'
  import MyBotsDialog from '../MyBotsDialog.svelte'
  import { closeReason, requestIdentity } from '../Channel.svelte'

  provideEnglish()

  let { team, channelId }: { team: Team; channelId: string } = $props()
  const access = useCowork()
  const host = useDashboardHost()
  const stack = useMobileStack()!
  const base = $derived('/teams/' + team.id)
  const path = $derived(base + '/channels/' + channelId)
  let snapshot = $state.raw<TeamSnapshot>()
  const channel = $derived(snapshot?.channels.find((c) => c.id === channelId))
  const label = $derived(
    channel?.kind === 'dm'
      ? (snapshot?.members.find((m) => m.user_id === channel.peer_user_id)?.display_name ??
          channel.peer_user_id ??
          channel.name)
      : '# ' + (channel?.name ?? ''),
  )
  type Batch = { messages: ChannelMessage<string | null>[] }
  let messages = $state.raw<Batch['messages']>([])
  let inbox = $state.raw<InboxItem[]>([])
  let dmId = $state('')
  let membersOpen = $state(false)
  let inviteOpen = $state(false)
  let botsOpen = $state(false)
  let busy = $state(false)
  let revoked = $state(false)
  let error = $state('')
  let feed: HTMLElement
  const lifetime = new AbortController()
  const presence = teamPresence(access.cowork, (fields) => {
    if (snapshot) snapshot = { ...snapshot, ...fields }
  }, lifetime.signal)
  let current: AbortController | undefined
  let watermark = 0
  let marking = false
  $effect(() => {
    if (!membersOpen && !inviteOpen && !botsOpen && !dmId) void tick().then(markRead)
  })
  let hasOlder = $state(false)
  let loadingOlder = $state(false)
  async function markRead() {
    if (document.hidden || membersOpen || inviteOpen || botsOpen || dmId || marking || !feed || lifetime.signal.aborted) return
    const bounds = feed.getBoundingClientRect()
    const visible = Array.from(feed.querySelectorAll<HTMLElement>('article[data-seq]'))
      .reverse()
      .find((row) => {
        const rect = row.getBoundingClientRect()
        return rect.top < bounds.bottom && rect.bottom > bounds.top
      })
    const seq = Number(visible?.dataset.seq ?? 0)
    if (seq <= Math.max(watermark, channel?.last_read_seq ?? 0)) return
    marking = true
    try {
      await access.cowork(path + '/read', { seq }, { signal: lifetime.signal })
      watermark = seq
      await access.summary.refresh()
    } catch (cause) {
      if (!lifetime.signal.aborted) toast.error(String(cause))
      return
    } finally {
      marking = false
    }
    void markRead()
  }
  async function refresh() {
    if (lifetime.signal.aborted) return
    current?.abort()
    presence.beginLoad()
    const controller = (current = new AbortController())
    const opts = { signal: controller.signal }
    try {
      const [data, batch, owned] = await Promise.all([
        access.cowork<TeamSnapshot>(base + '/snapshot?channel_id=' + channelId, undefined, opts),
        access.cowork<Batch>(path + '/messages', undefined, opts),
        access.cowork<{ items: InboxItem[] }>('/inbox?status=pending&team_id=' + team.id, undefined, opts),
      ])
      let rows = batch.messages
      let more = rows.length === 50
      while (more && messages.length && rows[0].seq > messages[0].seq) {
        const older = await access.cowork<Batch>(path + '/messages?cursor=' + rows[0].seq, undefined, opts)
        rows = [...older.messages, ...rows]
        more = older.messages.length === 50
      }
      if (controller.signal.aborted) return
      const follow = !messages.length || feed.scrollHeight - feed.clientHeight - feed.scrollTop < 64
      snapshot = presence.finishLoad(data)
      messages = rows
      hasOlder = more
      inbox = owned.items
      error = ''
      await tick()
      if (controller.signal.aborted) return
      if (follow) feed.scrollTop = feed.scrollHeight
      void markRead()
    } catch (cause) {
      if (!controller.signal.aborted) error = String(cause)
    }
  }
  async function loadOlder() {
    if (loadingOlder || !messages.length) return
    loadingOlder = true
    try {
      const first = messages[0].seq
      const batch = await access.cowork<Batch>(path + '/messages?cursor=' + first, undefined, {
        signal: lifetime.signal,
      })
      if (lifetime.signal.aborted || messages[0]?.seq !== first) return
      const height = feed.scrollHeight
      messages = [...batch.messages, ...messages]
      hasOlder = batch.messages.length === 50
      await tick()
      if (!lifetime.signal.aborted) feed.scrollTop += feed.scrollHeight - height
    } catch (cause) {
      if (!lifetime.signal.aborted) toast.error(String(cause))
    } finally {
      loadingOlder = false
    }
  }
  onMount(() => {
    void refresh()
    const socket = access.connectTeamWs(team.id, {
      onOpen: refresh,
      onEvent(event) {
        if (presence.receive(event)) return
        void access.summary.applyEvent(event)
        void refresh()
      },
      onMembershipRevoked() {
        revoked = true
        lifetime.abort()
        current?.abort()
        snapshot = undefined
        messages = []
        hasOlder = false
        error = 'You have left this team.'
        void access.summary.refresh()
      },
    })
    return () => {
      lifetime.abort()
      current?.abort()
      socket.close()
    }
  })
  async function act(item: InboxItem, card: RequestCard<string | null>, send: boolean) {
    if (busy) return
    busy = true
    try {
      if (send) await access.deliver(host, item, { ...card, target_team_bot_id: item.target_team_bot_id })
      else await access.cowork(base + '/requests/' + card.request_id + '/dismiss', {})
    } catch (cause) {
      toast.error(String(cause))
    } finally {
      await Promise.all([refresh(), access.summary.refresh()])
      busy = false
    }
  }
</script>

{#snippet directMessage()}
  <MobileChannelScreen {team} channelId={dmId} />
{/snippet}

<svelte:document onvisibilitychange={markRead} />
<button
  class="mobile-icon absolute right-4 top-[calc(env(safe-area-inset-top)+0.5rem)]"
  aria-label="Members"
  onclick={() => (membersOpen = true)}
  disabled={!channel}
>
  <UsersThreeIcon />
</button>
<div class="flex h-full min-h-0 flex-col">
  {#if error}{@render errorAlert(error, revoked ? undefined : refresh)}{/if}
  <div class="min-h-0 flex-1 space-y-4 overflow-auto py-2" bind:this={feed} onscroll={markRead}>
    {#if hasOlder}<Button variant="ghost" class="h-11 w-full" disabled={loadingOlder} onclick={loadOlder}>
        Load earlier messages
      </Button>{/if}
    {#if snapshot}
      {#each messages as message (message.id)}
        {@const member = snapshot.members.find((m) => m.user_id === message.sender_user_id)}
        {@const bot = snapshot.bots.find((b) => b.id === message.sender_team_bot_id)}
        <article data-seq={message.seq} class="grid gap-1 text-sm">
          <header>
            <strong>{bot?.name ?? member?.display_name ?? message.sender_user_id}</strong>
            {#if message.kind === 'bot_return' && message.sender_team_bot_id === null}
              <Badge variant="secondary">Bot reply</Badge>
            {/if}
            <MessageTime value={message.created_at} class="ml-2 text-muted-foreground" />
          </header>
          <MessageBody teamId={team.id} {message} members={snapshot} myId={access.userId} />
          {#each message.requests.filter((r) => r.status !== 'returned') as card (card.request_id)}
            {@const item = inbox.find((i) => i.request_id === card.request_id)}
            {@const target = requestIdentity(card, snapshot)}
            {@const receipt = hasReceipt(card.request_id)}
            <div>
              <Badge
                class="h-auto whitespace-normal"
                variant={card.status === 'pending' ? 'warning' : 'secondary'}
              >
                {target.name} · {card.status === 'pending'
                  ? receipt
                    ? 'Receipt pending'
                    : item
                      ? 'Waiting for your confirmation'
                      : 'Waiting for the owner’s confirmation'
                  : card.status === 'delivered'
                    ? target.bot?.work_status === 'processing' ? 'Processing' : 'Delivered'
                    : closeReason(card.close_reason)}
              </Badge>
              {#if item && card.status === 'pending'}
                <div class="mt-2 flex w-full gap-2" {@attach requireTap}>
                  {#if !receipt}<Button
                      variant="outline"
                      class="min-h-11 flex-1"
                      disabled={busy}
                      onclick={() => act(item, card, false)}
                    >
                      Dismiss
                    </Button>{/if}
                  <Button class="min-h-11 flex-[2]" disabled={busy} onclick={() => act(item, card, true)}>
                    {receipt ? 'Retry receipt' : 'Send to bot'}
                  </Button>
                </div>
              {/if}
            </div>
          {/each}
        </article>
      {:else}{@render emptyState('No messages yet')}{/each}
    {:else if !error}{@render loadingState('Loading messages…')}{/if}
  </div>
  {#if snapshot && channel}
    <div class="-mx-1 -mb-4 pb-[max(.5rem,env(safe-area-inset-bottom))]">
      <FileDropZone>
        {#key path}
          <Composer
            mobile
            channelPath={path}
            dmPeerId={channel.kind === 'dm' ? channel.peer_user_id : undefined}
            teamId={team.id}
            {label}
            members={snapshot}
            onlineUserIds={snapshot.online_user_ids}
            {refresh}
          />
        {/key}
      </FileDropZone>
    </div>
  {/if}
</div>
{#if snapshot && channel}
  <Sheet.Root bind:open={membersOpen}>
    <BottomSheet
      dismiss={() => (membersOpen = false)}
      aria-describedby={undefined}
      class="max-h-[80dvh] overflow-auto [&_aside]:w-full [&_aside]:border-0 [&_button]:min-h-11"
    >
      <Sheet.Title class="py-3 font-semibold">{label}</Sheet.Title>
      <MembersPanel
        mobile
        {presence}
        preference={snapshot.my_presence_preference}
        members={snapshot}
        {team}
        onlineUserIds={snapshot.online_user_ids}
        myId={access.userId}
        openDm={(id, title) =>
          stack.back(() => {
            if (id === channelId) return
            dmId = id
            stack.open({ backLabel: 'Back', title, content: directMessage, dismiss: () => (dmId = '') })
          })}
        openInvite={() => stack.back(() => (inviteOpen = true))}
        openBots={() => stack.back(() => (botsOpen = true))}
      />
    </BottomSheet>
  </Sheet.Root>
  <InviteDialog {team} bind:open={inviteOpen} />
  <MyBotsDialog {team} bind:open={botsOpen} onSaved={refresh} />
{/if}
