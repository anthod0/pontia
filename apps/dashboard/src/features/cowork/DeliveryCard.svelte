<script lang="ts">
  import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon'
  import * as Avatar from '$lib/components/ui/avatar'
  import { Badge } from '$lib/components/ui/badge'
  import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon'
  import PaperPlaneTiltIcon from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import { Button } from '$lib/components/ui/button'
  import { formatRelativeTime } from '$lib/format'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import type { BotAvatarColor, BotAvatarShape } from '../../api/types'
  import FileAttachments from './FileAttachments.svelte'
  import type { AttachmentSummary, InboxItem } from './types'

  let {
    item,
    teamName,
    deviceName,
    online,
    currentBot = false,
    mobile = false,
    busy = false,
    avatarShape = 'classic',
    avatarColor = 'aqua',
    onDismiss,
    onDeliver,
  }: {
    item: InboxItem
    teamName: string
    deviceName: string
    online: boolean
    currentBot?: boolean
    mobile?: boolean
    busy?: boolean
    avatarShape?: BotAvatarShape
    avatarColor?: BotAvatarColor
    onDismiss: (item: InboxItem) => void
    onDeliver: (item: InboxItem) => void
  } = $props()
  const attachments = $derived<AttachmentSummary[]>(JSON.parse(item.attachments_json ?? '[]'))
  const sender = $derived(item.is_self_trigger ? 'You' : item.sender_display_name)
  const diff = $derived.by(() => {
    if (!item.source_edited) return null
    const before = Array.from(item.snapshot_body),
      after = Array.from(item.latest_body)
    let start = 0,
      end = 0
    const limit = Math.min(before.length, after.length)
    while (start < limit && before[start] === after[start]) start++
    while (end < limit - start && before.at(-end - 1) === after.at(-end - 1)) end++
    return {
      prefix: after.slice(0, start).join(''),
      removed: before.slice(start, before.length - end).join(''),
      added: after.slice(start, after.length - end).join(''),
      suffix: after.slice(after.length - end).join(''),
    }
  })
</script>

<article class={['grid gap-1.5 rounded-item border bg-card p-3 text-sm', currentBot && 'border-primary/33']}>
  <header class="flex flex-wrap items-center gap-1.5">
    <Avatar.Root class="size-6"><Avatar.Fallback>{sender.slice(0, 1)}</Avatar.Fallback></Avatar.Root>
    <strong>{sender}</strong><ArrowRightIcon size={14} />
    <BotAvatar shape={avatarShape} color={avatarColor} class="size-[18px]" />
    <strong>{item.target_bot_name}</strong>
    {#if item.mention_kind === 'user'}<small class="text-muted-foreground">Via your default bot</small>{/if}
    {#if currentBot}<Badge variant="secondary">Current bot</Badge>{/if}
    {#if item.source_edited}<Badge variant="warning" class="ml-auto">Edited</Badge>
    {:else}<time class="ml-auto text-xs text-muted-foreground" datetime={item.created_at}>
        {formatRelativeTime(item.created_at, 'en')}
      </time>{/if}
  </header>
  <div class="grid gap-2 pl-[30px]">
    <small class="text-muted-foreground">{teamName} · #{item.channel_name}</small>
    <p class="whitespace-pre-wrap break-words text-[13.5px] leading-[1.65]">
      {#if diff}{diff.prefix}<del class="text-muted-foreground">{diff.removed}</del><mark
          class="bg-warning/15 text-foreground"
        >
          {diff.added}
        </mark>{diff.suffix}{:else}{item.latest_body}{/if}
    </p>
    {#if attachments.length}<FileAttachments files={attachments} teamId={item.team_id} />{/if}
    {#if diff}<small class="text-warning">
        {sender} edited the original message. The latest version will be sent.
      </small>{/if}
  </div>
  <footer class={['flex gap-2', mobile ? 'flex-col' : 'items-center justify-between pl-[30px]']}>
    <small class={['flex items-center gap-1.5 text-muted-foreground', mobile && 'pl-[30px]']}>
      <DesktopIcon size={14} />{deviceName}<span
        aria-label={online ? 'Online' : 'Offline'}
        role="img"
        class={['size-1.5 rounded-full', online ? 'bg-idle' : 'bg-inactive']}
      ></span>
    </small>
    <div class={mobile ? 'grid grid-cols-[1fr_2fr] gap-2' : 'flex gap-2'}>
      <Button
        variant="outline"
        size="sm"
        class={mobile ? 'h-11' : ''}
        disabled={busy}
        data-testid="dismiss-delivery"
        onclick={() => onDismiss(item)}
      >
        Dismiss
      </Button>
      <Button data-testid="confirm-delivery" size="sm" class={mobile ? 'h-11' : ''} disabled={busy} onclick={() => onDeliver(item)}>
        <PaperPlaneTiltIcon />Send to bot
      </Button>
    </div>
  </footer>
</article>
