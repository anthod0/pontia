<script lang="ts">
  import { createInfiniteQuery, createQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { statusLabel, botWorkStatusLabel } from '$lib/i18n/status'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { Button } from '$lib/components/ui/button'
  import * as Toggle from '$lib/components/ui/toggle-group'
  import Select from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import type { Destination } from '../../api/triggers'
  import { useDeviceRuntime } from '../../device/context'
  import { createBotList } from '../bots/botDirectory.svelte'
  import { topicListOptions } from '../bots/botTopicDetail.svelte'
  let {
    target = $bindable(),
    label = $bindable(''),
    allowSession = false,
  }: { target: Destination; label?: string; allowSession?: boolean } = $props()
  const device = useDeviceRuntime()
  const isBot = $derived(target.delivery_target_kind === 'bot')
  const id = $derived(target.delivery_target_id)
  const bots = createBotList(device, () => isBot)
  const topics = createInfiniteQuery(
    () => ({ ...topicListOptions(device, id, 'open'), enabled: isBot && !!id }),
    () => device.queryClient,
  )
  const sessions = createQuery(
    () => ({
      queryKey: [device.id, 'sessions', 'overview', 'trigger'],
      enabled: !isBot,
      queryFn: ({ signal }) => device.api.getSessionOverview({ sections: ['active'] }, { signal }),
    }),
    () => device.queryClient,
  )
  const chats = $derived([
    { id: '', title: $t('schedule.mainChat') },
    ...(topics.data?.pages.flatMap((p) => p.topics) ?? []),
  ])
  function botDetail(id: string, client: string) {
    const status = device.queryClient.getQueryData<import('../../api/types').BotSummary>([
      'bot-summary',
      id,
    ])?.status
    return status ? (status.kind === 'idle' ? $t('state.idle') : botWorkStatusLabel(status, $t)) : client
  }
  const options = $derived(
    isBot
      ? (bots.data ?? []).map((b) => ({
          id: b.bot_id,
          title: b.name,
          detail: botDetail(b.bot_id, b.client_type),
        }))
      : (sessions.data?.groups.active?.sessions ?? [])
          .filter((s) => ['busy', 'idle', 'waiting_for_interaction'].includes(s.state))
          .map((s) => ({
            id: s.session_id,
            title: s.title || s.session_id,
            detail: [s.client_type, s.workspace, statusLabel(s.state, $t)].filter(Boolean).join(' · '),
          })),
  )
  const chosen = $derived(options.find((o) => o.id === id))
  const chat = $derived(chats.find((c) => c.id === (target.delivery_topic_id ?? ''))?.title)
  const error = $derived(isBot ? (bots.error ?? topics.error) : sessions.error)
  $effect(() => {
    label = chosen ? chosen.title + (isBot ? ' · ' + (chat ?? target.delivery_topic_id) : '') : ''
  })
</script>

{#if allowSession}
  <Toggle.Root
    type="single"
    variant="outline"
    spacing={0}
    value={target.delivery_target_kind}
    onValueChange={(kind) => {
      if (kind === 'session' || kind === 'bot') {
        target.delivery_target_kind = kind
        target.delivery_target_id = ''
        target.delivery_topic_id = null
      }
    }}
  >
    <Toggle.Item value="bot">Bot</Toggle.Item><Toggle.Item value="session">{$t('trigger.session')}</Toggle.Item>
  </Toggle.Root>
{/if}
<div class={['grid min-w-0 gap-3', isBot && 'sm:grid-cols-2']}>
  <div class="grid min-w-0 gap-1.5">
    {isBot ? 'Bot' : $t('trigger.session')}
    <Select
      label={isBot ? 'Bot' : $t('trigger.session')}
      triggerClass="w-full"
      value={id}
      onValueChange={(v) => {
        target.delivery_target_id = v
        target.delivery_topic_id = null
      }}
      {options}
      keyOf={(o) => o.id}
      labelOf={(o) => o.title}
      loading={isBot ? bots.isLoading : sessions.isLoading}
    >
      {#snippet trigger()}<span class="truncate">
          {chosen?.title || id || $t(isBot ? 'schedule.chooseBot' : 'trigger.choose')}
        </span>{/snippet}
      {#snippet option(o)}<span class="grid min-w-0">
          <span class="truncate">{o.title}</span><small class="truncate text-muted-foreground">{o.detail}</small>
        </span>{/snippet}
    </Select>
  </div>
  {#if isBot}
    <div class="grid min-w-0 gap-1.5">
      {$t('schedule.chat')}
      <Select
        label={$t('schedule.chat')}
        triggerClass="w-full"
        disabled={!id}
        value={target.delivery_topic_id ?? ''}
        onValueChange={(v) => (target.delivery_topic_id = v || null)}
        options={chats}
        keyOf={(c) => c.id}
        labelOf={(c) => c.title}
      >
        {#snippet trigger()}<span class="truncate">{chat ?? target.delivery_topic_id}</span>{/snippet}
        {#snippet option(c)}<span class="truncate">{c.title}</span>{/snippet}
        {#snippet footer()}{#if topics.hasNextPage}<Button variant="ghost" onclick={() => topics.fetchNextPage()}>
              {$t('common.loadMore')}
            </Button>{/if}{/snippet}
      </Select>
    </div>
  {/if}
</div>
<p class="text-xs text-muted-foreground">{$t(isBot ? 'trigger.botHint' : 'trigger.sessionHint')}</p>
{#if error}<ErrorToast message={error} />{/if}
