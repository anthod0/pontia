<script module lang="ts">
  import type {
    Team,
    TeamSnapshot,
    ChannelSummary,
    ChannelMessage,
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
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { emptyState, errorAlert, loadingState } from './CoworkPresentation.svelte'
  import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Label } from '$lib/components/ui/label'
  import { Badge } from '$lib/components/ui/badge'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import * as Item from '$lib/components/ui/item'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as Avatar from '$lib/components/ui/avatar'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import { onMount, tick, untrack } from 'svelte'
  import { replaceState, goto } from '$app/navigation'
  import { page } from '$app/state'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import { useDashboardHost } from '../../device/hostContext'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { useCowork, CoworkError, hasReceipt } from './context'
  import InviteDialog from './InviteDialog.svelte'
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
    revision,
    calibrate,
  }: {
    team: Team
    channel: ChannelSummary
    snapshot: TeamSnapshot
    revision: number
    calibrate: () => Promise<void>
  } = $props()
  const path = $derived('/teams/' + team.id)
  const channelPath = $derived(path + '/channels/' + channel.id)
  const messagesPath = $derived(channelPath + '/messages')
  const myId = $derived(access.userId)
  const member = (id: string | null) => snapshot.members.find((m) => m.user_id === id)
  const userName = (id: string) => member(id)?.display_name ?? id
  const peer = $derived(member(channel.peer_user_id))
  const title = $derived(
    channel.kind === 'dm' ? (peer?.display_name ?? channel.peer_user_id ?? 'Member') : '# ' + channel.name,
  )
  const hasBot = $derived(snapshot.bots.some((b) => b.owner_user_id === myId))
  const invited = $derived(team.role !== 'owner' || snapshot.members.length > 1)
  let dismissed = $state(false)
  let inviteOpen = $state(false)
  let botsOpen = $state(false)
  let dialog = $state<'' | 'topic' | 'archive' | 'delete'>('')
  let topic = $state('')
  let editId = $state('')
  let draft = $state('')
  let deleteId = $state('')
  let busy = $state(false)
  let showMembers = $derived(page.url.searchParams.get('members') !== '0')
  let feed: HTMLElement
  let messages = $state.raw<ChannelMessage<string | null>[]>([])
  type Batch = { messages: typeof messages; sync_seq: number }
  let feedSync = $state(0)
  let olderAvailable = $state(false)
  let loading = $state(true)
  let error = $state('')
  let inbox = $state.raw<InboxItem[]>([])
  const lifetime = new AbortController()
  let version = 0
  let reading = false
  let readSeq = -1
  let feedReady = false
  let fetchingOlder = false
  onMount(() => () => lifetime.abort())
  async function refresh() {
    const request = ++version
    const firstSeq = messages[0]?.seq
    try {
      const opts = { signal: lifetime.signal }
      const [batch, owned] = await Promise.all([
        access.cowork<Batch>(messagesPath, undefined, opts),
        access.cowork<{ items: InboxItem[] }>('/inbox?status=pending&team_id=' + team.id, undefined, opts),
      ])
      let rows = batch.messages
      let more = rows.length === 50
      const anchor = !feedReady && page.url.hash.startsWith('#message-') ? page.url.hash.slice(9) : ''
      while (
        request === version &&
        more &&
        ((firstSeq && rows[0].seq > firstSeq) || (anchor && !rows.some((m) => m.id === anchor)))
      ) {
        const earlier = await access.cowork<Batch>(messagesPath + '?cursor=' + rows[0].seq, undefined, opts)
        rows = [...earlier.messages, ...rows]
        more = earlier.messages.length === 50
      }
      if (request !== version || lifetime.signal.aborted) return
      const follow = !messages.length || feed.scrollHeight - feed.scrollTop - feed.clientHeight < 64
      if (firstSeq && rows[0]?.seq < firstSeq) {
        rows = rows.filter((m) => m.seq >= firstSeq)
        more = true
      }
      const pagedDuringRefresh = firstSeq ? messages.filter((m) => m.seq < firstSeq) : []
      if (pagedDuringRefresh.length) more = olderAvailable
      messages = [...pagedDuringRefresh, ...rows]
      feedSync = batch.sync_seq
      inbox = owned.items
      olderAvailable = more
      error = ''
      await tick()
      if (lifetime.signal.aborted) return
      const target = anchor && document.getElementById('message-' + anchor)
      if (target) target.scrollIntoView({ block: 'center' })
      else if (follow) feed.scrollTop = feed.scrollHeight
      feedReady = true
      void markVisible()
    } catch (e) {
      if (request === version && !lifetime.signal.aborted) error = String(e)
    } finally {
      if (request === version) loading = false
    }
  }
  $effect(() => {
    void revision
    untrack(() => {
      void refresh()
    })
  })
  async function older() {
    if (fetchingOlder || !messages.length) return
    fetchingOlder = true
    const first = messages[0].seq
    try {
      const batch = await access.cowork<Batch>(messagesPath + '?cursor=' + first, undefined, {
        signal: lifetime.signal,
      })
      if (messages[0]?.seq !== first || lifetime.signal.aborted) return
      const height = feed.scrollHeight
      messages = [...batch.messages, ...messages]
      olderAvailable = batch.messages.length === 50
      await tick()
      if (!lifetime.signal.aborted) feed.scrollTop += feed.scrollHeight - height
    } catch (e) {
      if (!lifetime.signal.aborted) toast.error(String(e))
    } finally {
      fetchingOlder = false
    }
  }
  async function markVisible() {
    if (!feed || !feedReady || document.hidden || reading || lifetime.signal.aborted) return
    const { top, bottom } = feed.getBoundingClientRect()
    const visible = Array.from(feed.querySelectorAll<HTMLElement>('article[data-seq]'))
      .reverse()
      .find((el) => {
        const rect = el.getBoundingClientRect()
        return rect.top < bottom && rect.bottom > top
      })
    const seq = Number(visible?.dataset.seq ?? 0)
    if ((!visible && messages.length) || (readSeq >= 0 && seq <= Math.max(readSeq, channel.last_read_seq)))
      return
    reading = true
    try {
      await access.cowork(channelPath + '/read', { seq }, { signal: lifetime.signal })
      readSeq = seq
      await Promise.all([calibrate(), access.summary.refresh()])
    } catch (e) {
      if (!lifetime.signal.aborted) toast.error(String(e))
      return
    } finally {
      reading = false
    }
    void markVisible()
  }
  async function mutate(operation: () => Promise<void>) {
    if (busy) return
    busy = true
    try {
      await operation()
      if (!lifetime.signal.aborted) await Promise.all([refresh(), calibrate(), access.summary.refresh()])
    } catch (e) {
      toast.error(
        e instanceof CoworkError && e.status === 409
          ? 'The request has changed. Check the latest message.'
          : String(e),
      )
      if (!lifetime.signal.aborted) await refresh()
    } finally {
      busy = false
    }
  }
  function deliver(card: Card, item: InboxItem) {
    return mutate(async () => {
      await access.deliver(host, item, { ...card, target_team_bot_id: item.target_team_bot_id })
      toast.success('Delivered')
    })
  }
  function resolveRequest(card: Card, action: 'withdraw' | 'dismiss') {
    return mutate(() => access.cowork(path + '/requests/' + card.request_id + '/' + action, {}))
  }
  function saveEdit(id: string) {
    return mutate(async () => {
      await access.cowork(messagesPath + '/' + id, { body: draft }, { method: 'PATCH' })
      editId = ''
    })
  }
  function confirmAction() {
    return mutate(async () => {
      if (dialog === 'topic') await access.cowork(channelPath, { topic }, { method: 'PATCH' })
      else if (dialog === 'delete')
        await access.cowork(messagesPath + '/' + deleteId, undefined, { method: 'DELETE' })
      else if (dialog === 'archive') {
        await access.cowork(channelPath, undefined, { method: 'DELETE' })
        await goto('/teams/' + team.slug)
      }
      dialog = ''
    })
  }
  function toggleMembers() {
    const url = new URL(page.url)
    url.searchParams.set('members', showMembers ? '0' : '1')
    replaceState(url, page.state)
  }
</script>

<svelte:document onvisibilitychange={markVisible} />
<main class="flex min-w-0 flex-1 flex-col bg-surface">
  <header class="flex h-14 shrink-0 items-center gap-3 border-b bg-card px-5">
    {#if channel.kind === 'dm'}{@render humanAvatar(
        peer,
        'size-6',
        snapshot.online_user_ids.includes(peer?.user_id ?? ''),
      )}{/if}
    <h1 class="shrink-0 font-semibold">{title}</h1>
    <span class="flex-1 truncate text-sm text-muted-foreground">{channel.topic}</span>
    {#if team.role === 'owner' && channel.kind === 'channel'}<Button
        variant="ghost"
        size="sm"
        onclick={() => {
          topic = channel.topic ?? ''
          dialog = 'topic'
        }}
      >
        Edit topic
      </Button>
      {#if !channel.is_default}<Button variant="ghost" size="sm" onclick={() => (dialog = 'archive')}>
          Archive channel
        </Button>{/if}
    {/if}
    <Button
      variant="ghost"
      size="sm"
      onclick={toggleMembers}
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
  </header>
  {#if channel.is_default && !team.onboarding_dismissed_at && !dismissed && !(hasBot && invited)}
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
            await access.cowork(path + '/onboarding/dismiss', {})
            dismissed = true
          })}
      >
        Dismiss checklist
      </Button>
    </Item.Root>
  {/if}
  {#if error}{@render errorAlert(error, refresh)}{/if}
  <div class="min-h-0 flex-1 overflow-auto p-5" bind:this={feed} onscroll={markVisible}>
    <div class="mx-auto grid max-w-3xl gap-4">
      {#if olderAvailable}<Button variant="ghost" onclick={older}>Load earlier messages</Button>{/if}
      {#if !messages.length && !error}{#if loading}{@render loadingState(
            'Loading messages…',
          )}{:else}{@render emptyState('No messages yet')}{/if}{/if}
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
            {:else if message.kind === 'bot_return' && message.sender_team_bot_id === null}
              <Badge variant="secondary">Bot reply</Badge>
            {/if}
            <MessageTime value={message.created_at} class="ml-2 text-muted-foreground" />
            {#if !message.deleted_at && message.sender_user_id === myId && message.kind !== 'system'}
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
                  <DropdownMenu.Item
                    onSelect={() => {
                      editId = message.id
                      draft = message.body
                    }}
                  >
                    Edit
                  </DropdownMenu.Item>
                  <DropdownMenu.Item
                    variant="destructive"
                    onSelect={() => {
                      deleteId = message.id
                      dialog = 'delete'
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
              <Textarea aria-label="Edit message" maxlength={16000} bind:value={draft} />
              <div class="mt-2 flex justify-end gap-2">
                <Button size="sm" disabled={busy || (!draft.trim() && !message.attachments?.length)} onclick={() => saveEdit(message.id)}>
                  Save
                </Button><Button size="sm" variant="ghost" onclick={() => (editId = '')}>Cancel</Button>
              </div>
            {:else}<MessageBody teamId={team.id} {message} members={snapshot} {myId} />{/if}
            {#each message.requests as originalCard (originalCard.request_id)}
              {@const card =
                (snapshot.sync_seq >= feedSync &&
                  snapshot.active_requests.find((r) => r.request_id === originalCard.request_id)) ||
                originalCard}
              {#if card.status !== 'returned'}
                {@const target = requestIdentity(card, snapshot)}
                {@const mine =
                  inbox.find((i) => i.request_id === card.request_id) ??
                  access.summary.pendingItems.find((i) => i.request_id === card.request_id)}
                {@const pendingReceipt = hasReceipt(card.request_id)}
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
                      <Button size="sm" disabled={busy} onclick={() => deliver(originalCard, mine)}>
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
                    {#if card.local_reply_count}<span>
                        {card.local_reply_count} new {card.local_reply_count === 1 ? 'reply' : 'replies'}
                      </span>{/if}
                  {:else}<span class="text-muted-foreground">{closeReason(card.close_reason)}</span>{/if}
                </div>
              {/if}
            {/each}
          </div>
        </article>
      {/each}
    </div>
  </div>
  <div class="px-4 pb-[max(0.5rem,env(safe-area-inset-bottom))] md:px-8 md:pb-[max(1.25rem,env(safe-area-inset-bottom))]">
    {#key channelPath}
      <Composer
        {channelPath}
        teamId={team.id}
        label={title}
        members={snapshot}
        onlineUserIds={snapshot.online_user_ids}
        {refresh}
      />
    {/key}
  </div>
</main>
{#if showMembers}<MembersPanel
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
  />{/if}
<InviteDialog {team} bind:open={inviteOpen} />
<MyBotsDialog {team} bind:open={botsOpen} onSaved={calibrate} />
<Dialog.Root
  open={dialog === 'topic' && team.role === 'owner'}
  onOpenChange={(open) => {
    if (!open && !busy) dialog = ''
  }}
>
  <Dialog.Content aria-describedby={undefined}>
    <Dialog.Header><Dialog.Title>Edit topic</Dialog.Title></Dialog.Header>
    <form
      class="grid gap-4"
      onsubmit={(e) => {
        e.preventDefault()
        void confirmAction()
      }}
    >
      <div class="grid gap-2">
        <Label for="channel-topic">Channel topic</Label><Input id="channel-topic" bind:value={topic} />
      </div>
      <Dialog.Footer>
        <Button variant="outline" disabled={busy} onclick={() => (dialog = '')}>Cancel</Button><Button
          type="submit"
          disabled={busy}
        >
          Save
        </Button>
      </Dialog.Footer>
    </form>
  </Dialog.Content>
</Dialog.Root>
<AlertDialog.Root
  open={dialog === 'archive' || dialog === 'delete'}
  onOpenChange={(open) => {
    if (!open && !busy) dialog = ''
  }}
>
  <AlertDialog.Content aria-describedby={undefined}>
    <AlertDialog.Header>
      <AlertDialog.Title>
        {dialog === 'archive' ? 'Archive channel?' : 'Delete this message?'}
      </AlertDialog.Title>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel disabled={busy}>Cancel</AlertDialog.Cancel><AlertDialog.Action
        variant="destructive"
        disabled={busy}
        onclick={confirmAction}
      >
        {dialog === 'archive' ? 'Archive' : 'Delete'}
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
