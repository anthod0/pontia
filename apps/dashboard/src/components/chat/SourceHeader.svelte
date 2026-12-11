<script lang="ts">
  import { onDestroy, type Component } from 'svelte'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import ArrowUpRightIcon from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import BellSimpleIcon from 'phosphor-svelte/lib/BellSimpleIcon'
  import BotAvatar from '../bots/BotAvatar.svelte'
  import { createBotList } from '../../features/bots/botDirectory.svelte'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import ClockCountdownIcon from 'phosphor-svelte/lib/ClockCountdownIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import HandshakeIcon from 'phosphor-svelte/lib/HandshakeIcon'
  import InfoIcon from 'phosphor-svelte/lib/InfoIcon'
  import MoonStarsIcon from 'phosphor-svelte/lib/MoonStarsIcon'
  import RobotIcon from 'phosphor-svelte/lib/RobotIcon'
  import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon'
  import UserIcon from 'phosphor-svelte/lib/UserIcon'
  import { t, type MessageKey } from '$lib/i18n'
  import { copyText } from '$lib/copyText'
  import { dashboardPath, navigate } from '$lib/navigation'
  import type { SourceHeader } from '$lib/sourceHeader'
  import { sessionChatTitle } from '$lib/session-chat/sessionChat'
  import { useDeviceRuntime } from '../../device/context'
  import { topicListOptions } from '../../features/bots/botTopicDetail.svelte'
  import { scheduleTitle } from '../../features/schedules/format'
  import { scheduleDetail } from '../../features/schedules/queries'

  let { header }: { header: SourceHeader } = $props()

  const fields: Record<string, MessageKey> = {
    sender_name: 'sourceHeader.field.sender_name',
    sender_bot_id: 'sourceHeader.field.sender_bot_id',
    sender_topic_id: 'sourceHeader.field.sender_topic_id',
    message_id: 'sourceHeader.field.message_id',
    thread_id: 'sourceHeader.field.thread_id',
    hop: 'sourceHeader.field.hop',
    reply: 'sourceHeader.field.reply',
    session_id: 'sourceHeader.field.session_id',
    helper_session_id: 'sourceHeader.field.helper_session_id',
    schedule_id: 'sourceHeader.field.schedule_id',
  }

  const device = useDeviceRuntime()
  const attributes = $derived(Object.fromEntries(header.attributes) as Partial<Record<string, string>>)
  const senderBot = $derived(header.type === 'bot' ? attributes.sender_bot_id : undefined)
  const bots = createBotList(device, () => !!senderBot)
  const bot = $derived(senderBot ? bots.data?.find((entry) => entry.bot_id === senderBot) : undefined)
  let open = $state(false)
  const topicId = $derived(senderBot ? attributes.sender_topic_id : undefined)
  const sessionId = $derived(
    header.type === 'helper' || header.type === 'dreaming' ? attributes.session_id
      : header.type === 'system_notification' ? attributes.helper_session_id
        : undefined,
  )
  const scheduleId = $derived(header.type === 'schedule' ? attributes.schedule_id : undefined)

  const session = device.sessionQueries.createSessionQuery(() => sessionId ?? '', () => open && !!sessionId)
  const schedule = scheduleDetail(() => scheduleId ?? '', () => open && !!scheduleId)
  const topics = createInfiniteQuery(
    () => ({ ...topicListOptions(device, senderBot ?? '', 'open'), enabled: open && !!topicId }),
    () => device.queryClient,
  )

  const sessionTitle = $derived(sessionId && session.data ? sessionChatTitle(session.data, $t) : null)
  const scheduleName = $derived(scheduleId && schedule.data ? scheduleTitle(schedule.data) : null)
  const topicTitle = $derived(
    topicId ? topics.data?.pages.flatMap((page) => page.topics).find((topic) => topic.id === topicId)?.title ?? null : null,
  )

  const sources: Record<string, { icon: Component; label: MessageKey }> = {
    user: { icon: UserIcon, label: 'sourceHeader.you' },
    bot: { icon: RobotIcon, label: 'sourceHeader.bot' },
    helper: { icon: HandshakeIcon, label: 'sourceHeader.helper' },
    system_notification: { icon: BellSimpleIcon, label: 'sourceHeader.system' },
    schedule: { icon: ClockCountdownIcon, label: 'sourceHeader.schedule' },
    dreaming: { icon: MoonStarsIcon, label: 'sourceHeader.dreaming' },
    workflow: { icon: TreeStructureIcon, label: 'sourceHeader.workflow' },
  }
  const source = $derived(Object.hasOwn(sources, header.type) ? sources[header.type] : undefined)
  const Icon = $derived(source?.icon ?? InfoIcon)
  const label = $derived((senderBot && (bot?.name || attributes.sender_name)) || (source ? $t(source.label) : header.type))

  function resolvedName(name: string): string | null {
    if (name === 'sender_topic_id') return topicTitle
    if (name === 'session_id' || name === 'helper_session_id') return sessionTitle
    if (name === 'schedule_id') return scheduleName
    return null
  }

  const detailsId = $props.id()
  let copied = $state<string | null>(null)
  let copiedTimer: ReturnType<typeof setTimeout> | null = null
  onDestroy(() => {
    if (copiedTimer) clearTimeout(copiedTimer)
  })

  async function copy(name: string, value: string) {
    if (!(await copyText(value))) return
    copied = name
    if (copiedTimer) clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      copied = null
      copiedTimer = null
    }, 1600)
  }

</script>

{#snippet badge()}
  {#if bot}
    <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-3" />
  {:else}
    <Icon class="size-3 shrink-0" />
  {/if}
  <span class="truncate">{label}</span>
{/snippet}

<div class="-mb-1 flex min-w-0 max-w-full flex-col items-end gap-1 self-end text-[11px] leading-[14px] text-muted-foreground" data-source-header={header.type}>
  {#if header.attributes.length}
    <button
      type="button"
      class="inline-flex max-w-full items-center gap-1 rounded-action px-1 hover:bg-muted hover:text-heading focus-visible:outline-2 focus-visible:outline-ring"
      aria-expanded={open}
      aria-controls={open ? detailsId : undefined}
      title={open ? $t('sourceHeader.hideDetails') : $t('sourceHeader.showDetails')}
      onclick={() => (open = !open)}
      data-source-header-row
    >{@render badge()}</button>
  {:else}
    <span class="inline-flex max-w-full items-center gap-1 px-1" data-source-header-row>{@render badge()}</span>
  {/if}
  {#if open}
    <div
      id={detailsId}
      role="region"
      aria-label={$t('sourceHeader.details')}
      class="grid max-w-full grid-cols-[auto_minmax(0,1fr)_auto] items-baseline gap-x-2 gap-y-0.5 rounded-item bg-muted px-2 py-1.5 leading-4 text-muted-foreground"
      data-source-header-details
    >
      {#each header.attributes as [name, value] (name)}
        {@const label = fields[name] ? $t(fields[name]) : name}
        {@const resolved = resolvedName(name)}
        {@const isSession = sessionId && (name === 'session_id' || name === 'helper_session_id')}
        {@const isSchedule = scheduleId && name === 'schedule_id'}
        <span class="whitespace-nowrap">{label}</span>
        <span class={['min-w-0 font-mono text-[11px] text-foreground', name === 'reply' ? '[overflow-wrap:anywhere]' : 'truncate']} title={value}>
          {#if isSession || isSchedule}
            {@const path = isSession ? '/chat/' + encodeURIComponent(value) : '/schedules'}
            <a href={dashboardPath(path) + (isSchedule ? '?id=' + encodeURIComponent(value) : '')}
              class="inline-flex max-w-full items-center gap-0.5 underline-offset-2 hover:underline"
              onclick={(event) => {
                if (event.button || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return
                event.preventDefault()
                if (isSchedule) void navigate(path, { id: value })
                else void navigate(path)
              }}
            ><span class="truncate">{resolved ?? value}</span><ArrowUpRightIcon class="size-3 shrink-0" /></a>
            {#if resolved}<span class="ml-1.5 text-muted-foreground">{value}</span>{/if}
          {:else}
            {value}{#if resolved}<span class="ml-1.5 font-sans text-muted-foreground">{resolved}</span>{/if}
          {/if}
        </span>
        <button
          type="button"
          class="inline-flex size-[18px] items-center justify-center self-center rounded-action hover:text-heading focus-visible:outline-2 focus-visible:outline-ring"
          aria-label={copied === name ? $t('common.copied') : $t('common.copyNamed', { value: label })}
          title={copied === name ? $t('common.copied') : $t('common.copyNamed', { value: label })}
          onclick={() => copy(name, value)}
        >
          {#if copied === name}<CheckIcon class="size-3" />{:else}<CopyIcon class="size-3" />{/if}
        </button>
      {/each}
    </div>
  {/if}
</div>
