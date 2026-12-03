<script lang="ts">
  import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon'
  import PaperPlaneTiltIcon from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import { Button } from '$lib/components/ui/button'
  import { formatRelativeTime } from '$lib/format'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import type { BotAvatarColor, BotAvatarShape } from '../../api/types'
  import type { InboxItem } from './types'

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

<article
  class={[
    'grid gap-1.5 rounded-item border bg-card p-3 text-sm',
    currentBot && 'border-primary/33',
  ]}
>
  <header class="flex flex-wrap items-center gap-1.5">
    <span class="grid size-6 place-content-center rounded-full bg-muted">{sender.slice(0, 1)}</span>
    <strong>{sender}</strong><span aria-hidden="true">→</span>
    <BotAvatar shape={avatarShape} color={avatarColor} class="size-[18px]" />
    <strong>{item.target_bot_name}</strong>
    {#if item.mention_kind === 'user'}<small class="text-muted-foreground">Via your default bot</small>{/if}
    {#if currentBot}<small class="rounded-full bg-primary/10 px-1.5 text-primary">
        Current bot
      </small>{/if}
    {#if item.source_edited}<small class="ml-auto rounded-full bg-warning/10 px-1.5 text-warning">
        Edited
      </small>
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
    {#if diff}<small class="text-warning">{sender} edited the original message. The latest version will be sent.</small>{/if}
  </div>
  <footer class={['flex gap-2', mobile ? 'flex-col' : 'items-center justify-between pl-[30px]']}>
    <small class={['flex items-center gap-1.5 text-muted-foreground', mobile && 'pl-[30px]']}>
      <DesktopIcon size={14} />{deviceName}<span
        aria-label={online ? 'Online' : 'Offline'}
        role="img"
        class={['size-1.5 rounded-full', online ? 'bg-success' : 'bg-muted-foreground']}
      ></span>
    </small>
    <div class={mobile ? 'grid grid-cols-[1fr_2fr] gap-2' : 'flex gap-2'}>
      <Button
        variant="outline"
        size="sm"
        class={mobile ? 'h-11' : ''}
        disabled={busy}
        onclick={() => onDismiss(item)}
      >
        Dismiss
      </Button>
      <Button
        size="sm"
        class={mobile ? 'h-11' : ''}
        disabled={busy}
        onclick={() => onDeliver(item)}
      >
        <PaperPlaneTiltIcon />Send to bot
      </Button>
    </div>
  </footer>
</article>
