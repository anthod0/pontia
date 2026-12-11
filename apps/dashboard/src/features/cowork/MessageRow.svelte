<script module lang="ts">
  import type {
    Team,
    TeamSnapshot,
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
  import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Badge } from '$lib/components/ui/badge'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import type { createChannelFeed } from './channelFeed.svelte'
  import type { FeedChange } from './teamSession.svelte'
  import { showCoworkError } from './errorToast'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { useDashboardHost } from '../../device/hostContext'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { useCowork, CoworkError, hasReceipt } from './context'
  import { humanAvatar } from './MembersPanel.svelte'
  import MessageBody from './MessageBody.svelte'
  import InlineTopicCard from './InlineTopicCard.svelte'
  import type { ChannelMessage } from './types'
  let { message, team, channelId, snapshot, channelFeed, refresh, externalOpening = false, chat = false }: {
    message: ChannelMessage<string | null>
    team: Team
    channelId: string
    snapshot: TeamSnapshot
    channelFeed: ReturnType<typeof createChannelFeed>
    refresh: (change?: FeedChange) => Promise<void>
    externalOpening?: boolean
    chat?: boolean
  } = $props()
  const access = useCowork(), host = useDashboardHost()
  const myId = $derived(access.userId)
  const member = (id: string) => snapshot.members.find(m => m.user_id === id)
  const userName = (id: string) => member(id)?.display_name ?? id
  const sender = $derived(member(message.sender_user_id))
  const bot = $derived(snapshot.bots.find(b => b.id === message.sender_team_bot_id))
  const messages = $derived(channelFeed.messages)
  const parentPath = $derived('/teams/' + team.slug + '/c/' + channelId)
  let confirmDelete = $state(false)
  let editing = $state(false)
  let draft = $state('')
  let busy = $state(false)
  async function mutate(operation: () => Promise<unknown>, changedMessages: string[] = []) {
    if (busy) return
    busy = true
    try {
      await operation()
      await Promise.all([refresh({ full: false, changedMessages }), access.summary.refresh()])
    } catch (e) {
      if (e instanceof CoworkError && e.status === 409) toast.error('The request has changed. Check the latest message.')
      else showCoworkError(e)
      await Promise.all([refresh({ full: false, changedMessages }), access.summary.refresh()])
    } finally {
      busy = false
    }
  }
  function deliver(card: Card, item: InboxItem) {
    return mutate(async () => {
      await channelFeed.deliver(host, item, card)
      toast.success('Delivered')
    })
  }
  function resolveRequest(card: Card, action: 'withdraw' | 'dismiss') {
    return mutate(() => channelFeed.resolve(card, action))
  }
  function saveEdit() {
    return mutate(async () => {
      await access.api.editMessage(team.id, channelId, message.id, draft)
      editing = false
    }, [message.id])
  }
  function deleteMessage() {
    return mutate(async () => {
      await access.api.deleteMessage(team.id, channelId, message.id)
      confirmDelete = false
    }, [message.id])
  }
</script>


<article id={'message-' + message.id} data-seq={externalOpening ? undefined : message.seq} class="group/message flex gap-3 rounded-item target:bg-primary/10">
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
                editing = true
                draft = message.body
              }}
            >
              Edit
            </DropdownMenu.Item>
          {/if}
          <DropdownMenu.Item
            variant="destructive"
            onSelect={() => {
              confirmDelete = true
            }}
          >
            Delete
          </DropdownMenu.Item>
        </DropdownMenu.Content>
      </DropdownMenu.Root>
    {/if}
    {#if chat && !message.deleted_at && !message.topic && (message.kind === 'user' || message.kind === 'bot_return')}
      <Button variant="ghost" size="sm" class="pointer-fine:opacity-0 group-hover/message:opacity-100 group-focus-within/message:opacity-100" href={parentPath + '/t/new?from=' + message.id}>Start topic</Button>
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
    {#if editing && !message.deleted_at}
      <Textarea aria-label="Edit message" maxlength={MAX_MESSAGE_LENGTH} bind:value={draft} />
      <div class="mt-2 flex justify-end gap-2">
        <Button size="sm" disabled={busy || (!draft.trim() && !message.attachments?.length)} onclick={() => saveEdit()}>
          Save
        </Button><Button size="sm" variant="ghost" onclick={() => (editing = false)}>Cancel</Button>
      </div>
    {:else if message.system_event?.type === "topic_created"}<p class="text-muted-foreground">Started a topic</p>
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
    {#if chat && message.topic}<InlineTopicCard topic={message.topic} members={snapshot} href={parentPath + '/t/' + message.topic.id} />{/if}
  </div>
</article>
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
        onclick={() => deleteMessage()}
      >
        Delete
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
