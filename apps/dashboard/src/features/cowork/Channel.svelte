<script module lang="ts">
  import type { TeamPresence } from './presence.svelte'
  import type {
    Team,
    TeamSnapshot,
    ChannelSummary,
    Members,
    RequestCard,
    InboxItem,
  } from './types'
  type Card = RequestCard<string | null>
  export function requestIdentity(card: Card, roster: Members) {
    const bot =
      card.mention_kind === 'user' ? undefined : roster.bots.find((b) => b.id === card.target_team_bot_id)
    const owner = roster.members.find(
      (m) => m.user_id === (card.mention_kind === 'user' ? card.target_user_id : bot?.owner_user_id),
    )
    return {
      bot,
      owner,
      name: card.mention_kind === 'user' ? (owner?.display_name ?? 'Member') : (bot?.name ?? 'Bot'),
    }
  }
  const reasons: Record<string, string> = {
    rejected: 'Dismissed',
    withdrawn: 'Withdrawn',
    timeout: 'Timed out',
    source_deleted: 'Original message deleted',
    bot_unbound: 'Bot removed',
    sender_removed: 'Sender left the team',
    default_changed: 'Default bot changed',
    channel_archived: 'Channel archived',
  }
  export function closeReason(reason: string | null) {
    return reasons[reason ?? 'rejected'] ?? 'Closed'
  }
</script>

<script lang="ts">
  import { MAX_MESSAGE_LENGTH } from "@pontia/cowork-contract/constants"
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { emptyState, errorAlert, loadingState } from './CoworkPresentation.svelte'
  import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Badge } from '$lib/components/ui/badge'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import * as Item from '$lib/components/ui/item'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as Avatar from '$lib/components/ui/avatar'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import { createChannelFeed } from './channelFeed.svelte'
  import { channelViewport } from './channelViewport'
  import type { FeedChange } from './teamSession.svelte'
  import { onMount, untrack } from 'svelte'
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { useDashboardHost } from '../../device/hostContext'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { useCowork, CoworkError, hasReceipt } from './context'
  import InviteDialog from './InviteDialog.svelte'
  import ChannelSettings from './ChannelSettings.svelte'
  import { slide } from 'svelte/transition'
  import { linear } from 'svelte/easing'
  import { prefersReducedMotion } from 'svelte/motion'
  import MembersPanel, { humanAvatar } from './MembersPanel.svelte'
  import MessageBody from './MessageBody.svelte'
  import Composer from './Composer.svelte'
  import MyBotsDialog from './MyBotsDialog.svelte'

  const access = useCowork(),
    host = useDashboardHost()
  let {
    team,
    channel,
    snapshot,
    presence,
    channelId = channel?.id,
    loadingError = false,
    subscribe,
    calibrate,
    onUpdated,
  }: {
    team?: Team
    channel?: ChannelSummary
    channelId?: string
    snapshot?: TeamSnapshot
    presence?: TeamPresence
    loadingError?: boolean
    subscribe: (cid: string, callback: (change: FeedChange) => void) => () => void
    onUpdated: (updated: ChannelSummary) => void
    calibrate: (unscoped?: boolean) => Promise<void>
  } = $props()
  const myId = $derived(access.userId)
  const member = (id: string | null) => snapshot?.members.find((m) => m.user_id === id)
  const userName = (id: string) => member(id)?.display_name ?? id
  const peer = $derived(member(channel?.peer_user_id ?? null))
  const title = $derived(
    channel?.kind === 'dm' ? (peer?.display_name ?? channel.peer_user_id ?? 'Member') : '# ' + (channel?.name ?? ''),
  )
  const hasBot = $derived(snapshot?.bots.some((b) => b.owner_user_id === myId))
  const invited = $derived(team?.role !== 'owner' || (snapshot?.members.length ?? 0) > 1)
  let dismissed = $state(false)
  let inviteOpen = $state(false)
  let botsOpen = $state(false)
  let confirmDelete = $state(false)
  let editId = $state('')
  let draft = $state('')
  let deleteId = $state('')
  let busy = $state(false)
  const panel = $derived(page.url.searchParams.get('members'))
  const showSettings = $derived(panel === 'settings' && team?.role === 'owner' && channel?.kind === 'channel')
  const showMembers = $derived(!showSettings && panel !== '0')
  let feed: HTMLElement
  const lifetime = new AbortController()
  const channelFeed = untrack(() => team && channelId
    ? createChannelFeed(access, team.id, channelId, lifetime.signal)
    : undefined)
  const viewport = channelFeed && channelViewport(
    channelFeed, () => feed, () => channel?.last_read_seq, lifetime.signal, () => true,
  )
  const messages = $derived(channelFeed?.messages ?? [])
  const error = $derived(channelFeed?.error)
  const anchor = untrack(() => page.url.hash.startsWith('#message-') ? page.url.hash.slice(9) : undefined)

  onMount(() => {
    if (!channelFeed || !channelId || !viewport) return
    const stop = subscribe(channelId, viewport.refresh)
    void channelFeed.refresh(undefined, anchor)
    return () => {
      stop()
      lifetime.abort()
    }
  })
  let positioned = false
  $effect(() => {
    if (positioned || !channel || !snapshot || !channelFeed || channelFeed.loading || error || !viewport) return
    positioned = true
    void viewport.position(true, anchor)
  })
  async function mutate(operation: () => Promise<unknown>, changedMessages: string[] = []) {
    if (busy || !viewport) return
    busy = true
    try {
      await operation()
      if (!lifetime.signal.aborted) await Promise.all([viewport.refresh({ full: false, changedMessages }), access.summary.refresh()])
    } catch (e) {
      toast.error(
        e instanceof CoworkError && e.status === 409
          ? 'The request has changed. Check the latest message.'
          : String(e),
      )
      if (!lifetime.signal.aborted) await viewport.refresh()
    } finally {
      busy = false
    }
  }
  function deliver(card: Card, item: InboxItem) {
    if (!channelFeed) return
    return mutate(async () => {
      await channelFeed.deliver(host, item, card)
      toast.success('Delivered')
    })
  }
  function resolveRequest(card: Card, action: 'withdraw' | 'dismiss') {
    if (!channelFeed) return
    return mutate(() => channelFeed.resolve(card, action))
  }
  function saveEdit(teamId: string, cid: string, id: string) {
    return mutate(async () => {
      await access.api.editMessage(teamId, cid, id, draft)
      editId = ''
    }, [id])
  }
  function deleteMessage(teamId: string, cid: string) {
    return mutate(async () => {
      await access.api.deleteMessage(teamId, cid, deleteId)
      confirmDelete = false
    }, [deleteId])
  }
  function setMembers(open: boolean) {
    const url = new URL(page.url)
    url.searchParams.set('members', open ? '1' : '0')
    void goto(url, { replaceState: true, noScroll: true, keepFocus: true })
  }
</script>

<svelte:document onvisibilitychange={() => viewport?.markVisible()} />
<main class="flex min-w-0 flex-1 flex-col bg-surface">
  <header class="flex h-14 shrink-0 items-center gap-3 border-b bg-card px-5">
    {#if channel && snapshot}
      {#if channel.kind === 'dm'}{@render humanAvatar(
          peer,
          'size-6',
          snapshot.online_user_ids.includes(peer?.user_id ?? ''),
        )}{/if}
      <h1 class="shrink-0 font-semibold">{title}</h1>
      <span class="flex-1 truncate text-sm text-muted-foreground">{channel.topic}</span>
      <Button
        variant="ghost"
        size="sm"
        onclick={() => setMembers(!showMembers)}
        aria-label="Members"
        aria-expanded={showMembers}
      >
        <Avatar.Group>
          {#each snapshot.members.slice(0, 4) as person (person.user_id)}{@render humanAvatar(
              person,
              'size-6',
            )}{/each}
          <Avatar.GroupCount class="size-6">{snapshot.members.length}</Avatar.GroupCount>
        </Avatar.Group>
      </Button>
    {/if}
  </header>
  {#if team && channel?.is_default && channelFeed && !channelFeed.loading && !team.onboarding_dismissed_at && !dismissed && !(hasBot && invited)}
    <Item.Root size="sm" class="rounded-none border-b bg-card px-5" aria-label="Team setup checklist">
      <strong class="inline-flex items-center gap-1">Create team <CheckIcon /></strong>
      {#if team.role === 'owner'}<Button
          variant="link"
          size="sm"
          onclick={() => (inviteOpen = true)}
        >
          Invite members {#if invited}<CheckIcon />{/if}
        </Button>{/if}
      <Button size="sm" variant="outline" onclick={() => (botsOpen = true)}>
        Add my bots {#if hasBot}<CheckIcon />{/if}
      </Button>
      <Button
        size="sm"
        variant="ghost"
        class="ml-auto"
        disabled={busy}
        onclick={() =>
          mutate(async () => {
            await access.api.dismissOnboarding(team.id)
            dismissed = true
          })}
      >
        Dismiss checklist
      </Button>
    </Item.Root>
  {/if}
  {#if error && viewport && channel}{@render errorAlert(error, () => viewport.refresh())}{/if}
  <div class="min-h-0 flex-1 overflow-auto p-5" bind:this={feed} onscroll={() => viewport?.markVisible()}>
    <div class="mx-auto grid max-w-3xl gap-4">
      {#if !team || !channel || !snapshot || !channelFeed || !viewport || channelFeed.loading}
        {#if !loadingError}{@render loadingState('Loading messages…')}{/if}
      {:else}
      {#if channelFeed.hasOlder}<Button variant="ghost" onclick={viewport.older}>Load earlier messages</Button>{/if}
      {#if !messages.length && !error}{@render emptyState('No messages yet')}{/if}
      {#each messages as message (message.id)}
        {@const sender = member(message.sender_user_id)}
        {@const bot = snapshot.bots.find((b) => b.id === message.sender_team_bot_id)}
        <article id={'message-' + message.id} data-seq={message.seq} class="group/message flex gap-3">
          {#if message.sender_team_bot_id}<BotAvatar
              shape={bot?.avatar_shape ?? 'classic'}
              color={bot?.avatar_color ?? 'aqua'}
              class="size-9"
            />
          {:else}{@render humanAvatar(sender, 'size-9')}{/if}
          <div class="min-w-0 flex-1 text-sm">
            <strong>
              {message.sender_team_bot_id ? (bot?.name ?? 'Bot') : userName(message.sender_user_id)}
            </strong>
            {#if message.sender_team_bot_id}<Badge variant="secondary">
                {message.sender_user_id === myId ? 'Your bot' : userName(message.sender_user_id) + '’s bot'}
              </Badge>
            {:else if message.kind === 'bot_return' && message.mention_kind === 'user'}
              <span class="text-xs text-muted-foreground">· Bot reply</span>
            {/if}
            <MessageTime value={message.created_at} class="ml-2 text-muted-foreground" />
            {#if !message.deleted_at && (message.sender_user_id === myId || team.role === 'owner') && message.kind !== 'system'}
              <DropdownMenu.Root>
                <Tooltip.Root>
                  <Tooltip.Trigger>
                    {#snippet child({ props: tip })}<span {...tip} class="inline-flex">
                        <DropdownMenu.Trigger>
                          {#snippet child({ props: menu })}<Button
                              {...menu}
                              variant="ghost"
                              size="icon-xs"
                              class="ml-2 pointer-fine:opacity-0 group-hover/message:opacity-100 group-focus-within/message:opacity-100 data-[state=open]:opacity-100"
                              aria-label="Message actions"
                            >
                              <DotsThreeIcon />
                            </Button>{/snippet}
                        </DropdownMenu.Trigger>
                      </span>{/snippet}
                  </Tooltip.Trigger><Tooltip.Content>Message actions</Tooltip.Content>
                </Tooltip.Root>
                <DropdownMenu.Content align="end">
                  {#if message.sender_user_id === myId && message.kind !== 'bot_return'}
                    <DropdownMenu.Item
                      onSelect={() => {
                        editId = message.id
                        draft = message.body
                      }}
                    >
                      Edit
                    </DropdownMenu.Item>
                  {/if}
                  <DropdownMenu.Item
                    variant="destructive"
                    onSelect={() => {
                      deleteId = message.id
                      confirmDelete = true
                    }}
                  >
                    Delete
                  </DropdownMenu.Item>
                </DropdownMenu.Content>
              </DropdownMenu.Root>
            {/if}
            {#if message.source_request_id}
              {@const original = messages.find((m) =>
                m.requests.some((r) => r.request_id === message.source_request_id),
              )}
              {#if original}<blockquote class="my-1 truncate border-l-2 pl-2 text-muted-foreground">
                  <ArrowBendUpLeftIcon class="inline size-3" /> Reply to {userName(original.sender_user_id)}: {original.deleted_at
                    ? 'This message was deleted.'
                    : original.body}
                </blockquote>{/if}
            {/if}
            {#if editId === message.id && !message.deleted_at}
              <Textarea aria-label="Edit message" maxlength={MAX_MESSAGE_LENGTH} bind:value={draft} />
              <div class="mt-2 flex justify-end gap-2">
                <Button size="sm" disabled={busy || (!draft.trim() && !message.attachments?.length)} onclick={() => saveEdit(team.id, channel.id, message.id)}>
                  Save
                </Button><Button size="sm" variant="ghost" onclick={() => (editId = '')}>Cancel</Button>
              </div>
            {:else}<MessageBody teamId={team.id} {message} members={snapshot} {myId} />{/if}
            {#each message.requests as originalCard (originalCard.request_id)}
              {@const card = channelFeed.card(originalCard, snapshot)}
              {#if card.status !== 'returned'}
                {@const target = requestIdentity(card, snapshot)}
                {@const mine = channelFeed.item(card)}
                {@const pendingReceipt = mine && hasReceipt(mine.request_id)}
                <div class="mt-1.5 flex min-h-7 flex-wrap items-center gap-2 text-xs">
                  {#if message.requests.length > 1}{#if target.bot}<BotAvatar
                        shape={target.bot.avatar_shape ?? 'classic'}
                        color={target.bot.avatar_color ?? 'aqua'}
                        class="size-4"
                      />
                    {:else}{@render humanAvatar(target.owner, 'size-4')}{/if}{target.name}{/if}
                  {#if card.status === 'pending'}
                    <Badge variant="warning" class="h-auto whitespace-normal">
                      {pendingReceipt
                        ? 'Receipt pending'
                        : mine &&
                            card.is_self_trigger &&
                            !host.devices.some((d) => d.id === mine.target_device_id && d.state === 'online')
                          ? 'Device offline. Message not delivered.'
                          : mine
                            ? 'Waiting for your confirmation'
                            : `Waiting for confirmation from ${target.owner?.display_name ?? 'the owner'}`}
                    </Badge>
                    {#if mine}
                      {#if !pendingReceipt}<Button
                          size="sm"
                          variant="outline"
                          disabled={busy}
                          onclick={() => resolveRequest(card, 'dismiss')}
                        >
                          Dismiss
                        </Button>{/if}
                      <Button size="sm" disabled={busy} onclick={() => deliver(card, mine)}>
                        {pendingReceipt ? 'Retry receipt' : 'Send to bot'}
                      </Button>
                    {/if}
                    {#if message.sender_user_id === myId}<Button
                        size="sm"
                        variant="ghost"
                        disabled={busy}
                        onclick={() => resolveRequest(card, 'withdraw')}
                      >
                        Withdraw
                      </Button>{/if}
                  {:else if card.status === 'delivered'}
                    {#if target.bot?.work_status === 'processing'}<BotAvatar
                        working
                        shape={target.bot.avatar_shape ?? 'classic'}
                        color={target.bot.avatar_color ?? 'aqua'}
                        class="size-4"
                      /><Badge variant="secondary">Processing</Badge>
                    {:else}<Badge variant="secondary">Delivered</Badge>{/if}
                  {:else}<span class="text-muted-foreground">{closeReason(card.close_reason)}</span>{/if}
                </div>
              {/if}
            {/each}
          </div>
        </article>
      {/each}
      {/if}
    </div>
  </div>
  <div class="px-4 pb-[max(0.5rem,env(safe-area-inset-bottom))] md:px-8 md:pb-[max(1.25rem,env(safe-area-inset-bottom))]">
    {#if channel && team && snapshot && viewport}
      <Composer
        channelId={channel.id}
        dmPeerId={channel.kind === 'dm' ? channel.peer_user_id : undefined}
        teamId={team.id}
        label={title}
        members={snapshot}
        onlineUserIds={snapshot.online_user_ids}
        refresh={viewport.refresh}
      />
    {/if}
  </div>
</main>
{#if showSettings && team && channel}
  <ChannelSettings
    {team}
    {channel}
    {onUpdated}
    onClose={() => setMembers(false)}
    onArchived={() => calibrate(true)}
  />
{:else if showMembers}
    <div
      class="flex shrink-0 overflow-clip"
      transition:slide={{ axis: 'x', duration: prefersReducedMotion.current ? 0 : 200, easing: linear }}
    >
      {#if team && channel && snapshot && presence}
        <MembersPanel
          {presence}
          preference={snapshot.my_presence_preference}
          {team}
          members={snapshot}
          onlineUserIds={snapshot.online_user_ids}
          {myId}
          openDm={async (id) => {
            await calibrate()
            await goto('/teams/' + team.slug + '/c/' + id)
          }}
          openInvite={() => (inviteOpen = true)}
          openBots={() => (botsOpen = true)}
        />
      {:else}
        <aside aria-hidden="true" class="w-[300px] shrink-0 border-l bg-card"></aside>
      {/if}
    </div>
{/if}
{#if team && channel}
<InviteDialog {team} bind:open={inviteOpen} />
<MyBotsDialog {team} bind:open={botsOpen} onSaved={calibrate} />
<AlertDialog.Root
  open={confirmDelete}
  onOpenChange={(open) => {
    if (!open && !busy) confirmDelete = false
  }}
>
  <AlertDialog.Content aria-describedby={undefined}>
    <AlertDialog.Header>
      <AlertDialog.Title>Delete this message?</AlertDialog.Title>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel disabled={busy}>Cancel</AlertDialog.Cancel><AlertDialog.Action
        variant="destructive"
        disabled={busy}
        onclick={() => deleteMessage(team.id, channel.id)}
      >
        Delete
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
{/if}
