<script lang="ts">
  import { onDestroy, type Component } from 'svelte'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import ArrowUpRightIcon from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import BellSimpleIcon from 'phosphor-svelte/lib/BellSimpleIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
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
  // sender_name is already the visible sender, so the details skip it.
  const rows = $derived(header.attributes.filter(([name]) => name !== 'sender_name'))
  const senderBot = $derived(header.type === 'bot' ? attributes.sender_bot_id : undefined)
  const topicId = $derived(senderBot ? attributes.sender_topic_id : undefined)
  const sessionId = $derived(
    header.type === 'helper' || header.type === 'dreaming' ? attributes.session_id
      : header.type === 'system_notification' ? attributes.helper_session_id
        : undefined,
  )
  const scheduleId = $derived(header.type === 'schedule' ? attributes.schedule_id : undefined)

  const session = device.sessionQueries.createSessionQuery(() => sessionId ?? '', () => !!sessionId)
  const schedule = scheduleDetail(() => scheduleId ?? '', () => !!scheduleId)
  const topics = createInfiniteQuery(
    () => ({ ...topicListOptions(device, senderBot ?? '', 'open'), enabled: !!topicId }),
    () => device.queryClient,
  )

  const sessionTitle = $derived(sessionId && session.data ? sessionChatTitle(session.data, $t) : null)
  const scheduleName = $derived(scheduleId && schedule.data ? scheduleTitle(schedule.data) : null)
  const topicTitle = $derived(
    topicId ? topics.data?.pages.flatMap((page) => page.topics).find((topic) => topic.id === topicId)?.title ?? null : null,
  )

  type Place = { label: string; mono?: boolean; href?: string; open?: () => void }
  type Identity = { icon: Component; who: string; where?: Place; hop?: string }

  const short = (id: string) => (id.length > 12 ? `${id.slice(0, 9)}…` : id)
  const sessionPlace = (id: string, label?: string): Place => ({
    label: label ?? sessionTitle ?? short(id),
    mono: !label && !sessionTitle,
    href: dashboardPath('/chat/' + encodeURIComponent(id)),
    open: () => void navigate('/chat/' + encodeURIComponent(id)),
  })

  const identity = $derived.by((): Identity => {
    const a = attributes
    switch (header.type) {
      case 'user':
        return { icon: UserIcon, who: $t('sourceHeader.you'), where: { label: $t('sourceHeader.botChat') } }
      case 'bot':
        if (!a.sender_bot_id) return { icon: RobotIcon, who: $t('sourceHeader.botInstruction') }
        return {
          icon: RobotIcon,
          who: a.sender_name || short(a.sender_bot_id),
          where: a.sender_topic_id
            ? { label: `#${topicTitle ?? short(a.sender_topic_id)}`, mono: !topicTitle }
            : { label: $t('sourceHeader.main') },
          hop: a.hop,
        }
      case 'helper':
        return { icon: HandshakeIcon, who: $t('sourceHeader.helper'), where: a.session_id ? sessionPlace(a.session_id) : undefined }
      case 'system_notification':
        return {
          icon: BellSimpleIcon,
          who: $t('sourceHeader.systemNotice'),
          where: a.helper_session_id
            ? sessionPlace(a.helper_session_id, `${$t('sourceHeader.helper')} · ${sessionTitle ?? short(a.helper_session_id)}`)
            : undefined,
        }
      case 'schedule':
        return {
          icon: ClockCountdownIcon,
          who: $t('sourceHeader.schedule'),
          where: a.schedule_id
            ? {
                label: scheduleName ?? short(a.schedule_id),
                mono: !scheduleName,
                href: dashboardPath('/schedules') + '?id=' + encodeURIComponent(a.schedule_id),
                open: () => void navigate('/schedules', { id: a.schedule_id }),
              }
            : undefined,
        }
      case 'dreaming':
        return {
          icon: MoonStarsIcon,
          who: $t('sourceHeader.dreaming'),
          where: a.session_id ? sessionPlace(a.session_id, $t('sourceHeader.openSession')) : undefined,
        }
      case 'workflow':
        return { icon: TreeStructureIcon, who: $t('sourceHeader.workflow') }
      default:
        return { icon: InfoIcon, who: header.type }
    }
  })

  function resolvedName(name: string): string | null {
    if (name === 'sender_topic_id') return topicTitle
    if (name === 'session_id' || name === 'helper_session_id') return sessionTitle
    if (name === 'schedule_id') return scheduleName
    return null
  }

  const detailsId = $props.id()
  let open = $state(false)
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

  function follow(event: MouseEvent, place: Place) {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
    event.preventDefault()
    place.open?.()
  }
</script>

<div class="-mb-0.5 mt-1 flex w-full min-w-0 flex-col items-end gap-1" data-source-header={header.type}>
  <div class="flex min-w-0 max-w-full items-center gap-1.5 px-1 text-xs leading-[18px] text-muted-foreground" data-source-header-row>
    <identity.icon class="size-3.5 shrink-0" />
    <span class="shrink-0 font-medium text-heading">{identity.who}</span>
    {#if identity.where}
      {@const place = identity.where}
      <span class="shrink-0 opacity-55" aria-hidden="true">·</span>
      {#if place.href}
        <a
          href={place.href}
          title={place.label}
          class={['inline-flex min-w-0 items-center gap-0.5 underline-offset-2 hover:text-heading hover:underline', place.mono && 'font-mono text-[11px]']}
          onclick={(event) => follow(event, place)}
        ><span class="truncate">{place.label}</span><ArrowUpRightIcon class="size-[11px] shrink-0 opacity-80" /></a>
      {:else}
        <span class={['min-w-0 truncate', place.mono && 'font-mono text-[11px]']} title={place.label}>{place.label}</span>
      {/if}
    {/if}
    {#if identity.hop}
      <span class="shrink-0 opacity-55" aria-hidden="true">·</span>
      <span class="shrink-0 font-mono text-[11px] opacity-85">{$t('sourceHeader.hop', { hop: identity.hop })}</span>
    {/if}
    {#if rows.length}
      <button
        type="button"
        class={['-mr-1 ml-1.5 inline-flex size-[18px] shrink-0 items-center justify-center rounded-action hover:text-heading focus-visible:outline-2 focus-visible:outline-ring', open && 'text-heading']}
        aria-expanded={open}
        aria-controls={detailsId}
        aria-label={open ? $t('sourceHeader.hideDetails') : $t('sourceHeader.showDetails')}
        title={open ? $t('sourceHeader.hideDetails') : $t('sourceHeader.showDetails')}
        onclick={() => (open = !open)}
      >
        <CaretDownIcon class={`size-3 transition-transform ${open ? 'rotate-180' : ''}`} />
      </button>
    {/if}
  </div>
  {#if open}
    <div
      id={detailsId}
      role="region"
      aria-label={$t('sourceHeader.details')}
      class="grid max-w-full grid-cols-[auto_minmax(0,1fr)_auto] items-baseline gap-x-3.5 gap-y-1 rounded-item bg-muted py-2.5 pl-3 pr-2 text-[11.5px] leading-[17px] text-muted-foreground"
      data-source-header-details
    >
      {#each rows as [name, value] (name)}
        {@const label = fields[name] ? $t(fields[name]) : name}
        {@const resolved = resolvedName(name)}
        <span class="whitespace-nowrap">{label}</span>
        <span class={['min-w-0 font-mono text-[11px] text-foreground', name === 'reply' ? '[overflow-wrap:anywhere]' : 'truncate']} title={value}>
          {value}{#if resolved}<span class="ml-1.5 font-sans text-muted-foreground">{resolved}</span>{/if}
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
