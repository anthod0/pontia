<script lang="ts">
  import { showCoworkError } from '../errorToast'
  import MobileForumScreen from './MobileForumScreen.svelte'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { errorAlert, emptyState, messageSkeleton } from '../CoworkPresentation.svelte'
  import { Badge } from '$lib/components/ui/badge'
  import { Button } from '$lib/components/ui/button'
  import { provideEnglish } from '$lib/i18n/context'
  import { onMount, tick, untrack } from 'svelte'
  import type { createTeamSession } from '../teamSession.svelte'
  import { createChannelFeed } from '../channelFeed.svelte'
  import { channelViewport } from '../channelViewport'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { useDashboardHost } from '../../../device/hostContext'
  import { useCowork, hasReceipt } from '../context'
  import type { Team, InboxItem, RequestCard, TopicSummary, ChannelSummary } from '../types'
  import { requireTap } from './MobileTeamMessagesScreen.svelte'
  import Composer from '../Composer.svelte'
  import InlineTopicCard from '../InlineTopicCard.svelte'
  import InviteDialog from '../InviteDialog.svelte'
  import MembersPanel from '../MembersPanel.svelte'
  import FileDropZone from '../../../components/chat/FileDropZone.svelte'
  import MessageBody from '../MessageBody.svelte'
  import MyBotsDialog from '../MyBotsDialog.svelte'
  import { closeReason, requestIdentity } from '../MessageRow.svelte'

  provideEnglish()

  let { team, channelId, session, anchor, active, openChannel, openTopic, openNew }: {
    team: Team
    channelId: string
    anchor?: string
    active: boolean
    openChannel: (id: string, title: string) => void
    openTopic: (topic: TopicSummary, jump: (message: string) => void) => void
    openNew: (channel: ChannelSummary, source: string | undefined, jump: (message: string) => void) => void
    session: ReturnType<typeof createTeamSession>
  } = $props()
  const access = useCowork()
  const host = useDashboardHost()
  const stack = useMobileStack()!
  const lifetime = new AbortController()
  const snapshot = $derived(session.snapshot)
  const channel = $derived(snapshot?.channels.find((c) => c.id === channelId))
  const label = $derived(
    channel?.kind === 'dm'
      ? (snapshot?.members.find((m) => m.user_id === channel.peer_user_id)?.display_name ??
          channel.peer_user_id ??
          channel.name)
      : '# ' + (channel?.name ?? ''),
  )
  let topicsOpen = $state(false)
  let highlighted = $state<string>()
  let membersOpen = $state(false)
  let inviteOpen = $state(false)
  let botsOpen = $state(false)
  let busy = $state(false)
  let feed: HTMLElement
  const channelFeed = untrack(() => {
    const first = session.takeInitialFeed(channelId)
    return createChannelFeed(access, team.id, channelId, lifetime.signal, first && 'messages' in first ? first : undefined)
  })
  const error = $derived(session.error || channelFeed.error)
  const uncovered = $derived(!membersOpen && !inviteOpen && !botsOpen && active && !topicsOpen)
  const { refresh, older, markVisible } = channelViewport(
    channelFeed, () => feed, () => channel?.last_read_seq, lifetime.signal, () => uncovered,
  )
  $effect(() => {
    if (uncovered) void tick().then(markVisible)
  })
  onMount(() => {
    const stop = session.subscribe(channelId, refresh)
    highlighted = anchor
    void refresh(undefined, anchor)
    return () => {
      stop()
      lifetime.abort()
    }
  })
  async function jump(id: string) {
    highlighted = id
    if (!channelFeed.messages.some(m => m.id === id)) await channelFeed.refresh()
    while (!lifetime.signal.aborted && channelFeed.hasOlder && !channelFeed.messages.some(m => m.id === id)) {
      await channelFeed.older()
      if (channelFeed.error) return
    }
    await tick()
    feed?.querySelector<HTMLElement>('#message-' + CSS.escape(id))?.scrollIntoView({block: 'center'})
    void markVisible()
  }
  function topicLink(node: HTMLElement, topic: TopicSummary) {
    function follow(event: MouseEvent) {
      if (!(event.target instanceof Element) || !event.target.closest('a')) return
      if (event.button || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return
      event.preventDefault()
      openTopic(topic, jump)
    }
    node.addEventListener('click', follow)
    return { destroy: () => node.removeEventListener('click', follow) }
  }
  async function act(item: InboxItem, card: RequestCard<string | null>, send: boolean) {
    if (busy) return
    busy = true
    try {
      if (send) await channelFeed.deliver(host, item, card)
      else await channelFeed.resolve(card, 'dismiss')
    } catch (cause) {
      showCoworkError(cause)
    } finally {
      await Promise.all([refresh(), access.summary.refresh()])
      busy = false
    }
  }
</script>

<svelte:document onvisibilitychange={markVisible} />
<button
  class="mobile-icon absolute right-4 top-[calc(env(safe-area-inset-top)+0.5rem)]"
  data-testid="channel-members"
  aria-label="Members"
  onclick={() => (membersOpen = true)}
  disabled={!channel}
>
  <UsersThreeIcon />
</button>
<div class="flex h-full min-h-0 flex-col">
  {#if error}{@render errorAlert(error, () => Promise.all([session.calibrate(), refresh()]))}{/if}
  {#if channel?.kind === 'channel'}
    <Button variant="ghost" class="min-h-11 self-end" onclick={() => (topicsOpen = true)}>Topics</Button>
  {/if}
  <div class="min-h-0 flex-1 space-y-4 overflow-auto py-2" bind:this={feed} onscroll={markVisible}>
    {#if snapshot && channelFeed.hasOlder}<Button variant="ghost" class="h-11 w-full" disabled={channelFeed.loadingOlder} onclick={older}>
        Load earlier messages
      </Button>{/if}
    {#if snapshot && !channelFeed.loading}
      {#each channelFeed.messages as message (message.id)}
        {@const member = snapshot.members.find((m) => m.user_id === message.sender_user_id)}
        {@const bot = snapshot.bots.find((b) => b.id === message.sender_team_bot_id)}
        <article id={'message-' + message.id} data-seq={message.seq} class={['grid gap-1 text-sm', highlighted === message.id && 'bg-primary/10']}>
          <header>
            <strong>{bot?.name ?? member?.display_name ?? message.sender_user_id}</strong>
            {#if message.kind === 'bot_return' && message.mention_kind === 'user'}
              <span class="text-xs text-muted-foreground">· Bot reply</span>
            {/if}
            <MessageTime value={message.created_at} class="ml-2 text-muted-foreground" />
          </header>
          <MessageBody teamId={team.id} {message} members={snapshot} myId={access.userId} />
          {#each message.requests as original (original.request_id)}
            {@const card = channelFeed.card(original, snapshot)}
            {#if card.status !== 'returned'}
              {@const item = channelFeed.item(card)}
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
                        data-testid="dismiss-delivery"
                        class="min-h-11 flex-1"
                        disabled={busy}
                        onclick={() => act(item, card, false)}
                      >
                        Dismiss
                      </Button>{/if}
                    <Button data-testid="confirm-delivery" class="min-h-11 flex-[2]" disabled={busy} onclick={() => act(item, card, true)}>
                      {receipt ? 'Retry receipt' : 'Send to bot'}
                    </Button>
                  </div>
                {/if}
              </div>
            {/if}
          {/each}
          {#if channel?.kind === 'channel'}
            {#if message.topic}
              <div use:topicLink={message.topic}>
                <InlineTopicCard topic={message.topic} members={snapshot} href={'/teams/' + team.slug + '/c/' + channelId + '/t/' + message.topic.id} />
              </div>
            {:else if !message.deleted_at && (message.kind === 'user' || message.kind === 'bot_return')}
              <Button variant="ghost" class="min-h-11 justify-self-start" onclick={() => openNew(channel, message.id, jump)}>Start topic</Button>
            {/if}
          {/if}
        </article>
      {:else}{#if !error}{@render emptyState('No messages yet')}{/if}{/each}
    {:else if !error}{@render messageSkeleton('Loading messages…', channel?.kind === 'dm' ? 'mobile-dm' : 'mobile-channel')}{/if}
  </div>
  {#if snapshot && channel}
    <div data-testid={`channel-composer-${channelId}`} class="-mx-1 -mb-4 pb-[max(.5rem,env(safe-area-inset-bottom))]">
      <FileDropZone>
        {#key channelId}
          <Composer
            mobile
            {channelId}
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
{#if snapshot && channel && session.presence}
  <Sheet.Root bind:open={membersOpen}>
    <BottomSheet
      dismiss={() => (membersOpen = false)}
      aria-describedby={undefined}
      class="max-h-[80dvh] overflow-auto [&_aside]:w-full [&_aside]:border-0 [&_button]:min-h-11"
    >
      <Sheet.Title class="py-3 font-semibold">{label}</Sheet.Title>
      <MembersPanel
        mobile
        presence={session.presence}
        preference={snapshot.my_presence_preference}
        members={snapshot}
        {team}
        onlineUserIds={snapshot.online_user_ids}
        myId={access.userId}
        openDm={async (id, title) => {
          await session.calibrate()
          stack.back(() => {
            if (id === channelId) return
            openChannel(id, title)
          })
        }}
        openInvite={() => stack.back(() => (inviteOpen = true))}
        openBots={() => stack.back(() => (botsOpen = true))}
      />
    </BottomSheet>
  </Sheet.Root>
  <InviteDialog {team} bind:open={inviteOpen} />
  <MyBotsDialog {team} bind:open={botsOpen} onSaved={session.calibrate} />
{/if}
{#if channel?.kind === 'channel'}
  <Sheet.Root bind:open={topicsOpen}>
    <BottomSheet dismiss={() => (topicsOpen = false)} aria-describedby={undefined} class="max-h-[80dvh] overflow-auto">
      <Sheet.Title class="py-3 font-semibold">Topics</Sheet.Title>
      <MobileForumScreen {team} {channel} {session}
        openTopic={topic => stack.back(() => openTopic(topic, jump))}
        openNew={() => stack.back(() => openNew(channel!, undefined, jump))} />
    </BottomSheet>
  </Sheet.Root>
{/if}
