<script lang="ts">
  import type { Snippet } from 'svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import ChatCircleIcon from 'phosphor-svelte/lib/ChatCircleIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import { Button } from '$lib/components/ui/button'
  import { t, currentLocale } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { formatRelativeTime } from '$lib/format'
  import { entryText, plainLine } from '$lib/botQuote'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { dashboardClient } from '../../clients'
  import type { Bot } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { botSummaryOptions } from '../../features/bots/botDirectory.svelte'
  import { openBotView } from '../../features/bots/topicRoute'
  import { scheduleList } from '../../features/schedules/queries'
  import { triggerList } from '../../features/triggers/queries'
  import BotSettingsForm from './BotSettingsForm.svelte'
  import BotAvatar from './BotAvatar.svelte'
  import BotClientSummary from './BotClientSummary.svelte'
  import BotTopicRows from './BotTopicRows.svelte'

  let {
    bot,
    last,
    menu,
    archive,
    remove,
  }: { bot: Bot; last: boolean; menu: Snippet<[Bot]>; archive: () => void; remove: () => void } =
    $props()
  let editing = $state(false)
  const showForm = $derived(editing && !bot.archived_at)
  const device = useDeviceRuntime()
  const id = $derived(bot.bot_id)
  const summary = createQuery(
    () => botSummaryOptions(device, id),
    () => device.queryClient,
  )
  const latest = $derived(summary.data?.latest)
  const preview = $derived(
    latest && 'content' in latest ? plainLine(latest.kind === 'peer_message' ? latest.content : entryText(latest)) : '',
  )
  const instructions = createQuery(
    () => ({ queryKey: ['bot-instructions', id], queryFn: ({ signal }) => device.api.getBotInstructions(id, signal) }),
    () => device.queryClient,
  )
  const schedules = scheduleList()
  const triggers = triggerList(device)
  const deliveries = [
    { label: 'schedule.title', path: '/schedules', query: schedules },
    { label: 'trigger.title', path: '/triggers', query: triggers },
  ] as const
  const date = (value: string) => new Date(value).toLocaleDateString($currentLocale, { dateStyle: 'medium' })
  const chat = () => openBotView(id)
</script>

<section class="mx-auto max-w-[1080px] text-sm max-md:px-4">
  <nav class="mb-5 flex items-center gap-2 text-13">
    <button class="flex items-center gap-1 text-muted-foreground hover:text-heading" onclick={() => navigate('/bots')}>
      <CaretLeftIcon />{$t('bots.title')}
    </button>
    <span class="text-muted-foreground">/</span><span class="truncate">{bot.name}</span>
  </nav>
  <header class="mb-6 flex flex-wrap items-start gap-4">
    <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-14" />
    <div class="min-w-0 flex-1 basis-48">
      <div class="flex items-center gap-2">
        <h1 class="truncate text-2xl font-semibold text-heading">{bot.name}</h1>
        {#if bot.archived_at}<span class="shrink-0 rounded-chip bg-muted px-2 py-1 text-xs">
            {$t('botTopics.archived')}
          </span>{/if}
      </div>
      <p class="mt-1 mb-2 break-words text-muted-foreground">{bot.description ?? ''}</p>
      <BotClientSummary {bot} />
    </div>
    <div class="flex items-center gap-2">
      {#if bot.archived_at}
        <Button variant="outline" onclick={chat}><ChatCircleIcon />{$t('bots.viewChat')}</Button>
        <Button onclick={archive}>{$t('bots.unarchive')}</Button>
      {:else}
        {#if !editing}
          <Button variant="outline" onclick={() => (editing = true)}><PencilSimpleIcon />{$t('common.edit')}</Button>
        {/if}
        <Button onclick={chat}><ChatCircleIcon />{$t('bots.openChat')}</Button>
      {/if}
      {@render menu(bot)}
    </div>
  </header>
  {#if bot.archived_at}
    <p class="mb-5 flex items-center gap-2 rounded-panel border border-dashed p-3 text-13 text-muted-foreground">
      <ArchiveIcon class="shrink-0" />{$t('bots.archivedOn', { date: date(bot.archived_at) })} · {$t('bots.readOnly')}
    </p>
  {/if}
  {#if showForm}
    <section class="mb-6 rounded-panel border bg-card p-4 md:p-6">
      <h2 class="mb-4 font-semibold">{$t('bots.config')}</h2>
      <BotSettingsForm {bot} oncancel={() => (editing = false)} onsaved={() => (editing = false)} />
    </section>
  {/if}
  <div class="grid grid-cols-1 gap-6 lg:grid-cols-[minmax(0,1fr)_300px]">
    <div class="min-w-0">
      <button
        class="flex w-full items-center gap-3 rounded-panel border bg-card px-4 py-4 text-13 hover:bg-muted"
        onclick={chat}
      >
        <ChatCircleIcon class="size-4 shrink-0" /><span class="shrink-0 font-medium">{$t('schedule.mainChat')}</span>
        <span class="flex-1 truncate text-left text-muted-foreground">{preview}</span>
        {#if latest}<time class="shrink-0 text-xs text-muted-foreground" datetime={latest.created_at}>
            {formatRelativeTime(latest.created_at, $currentLocale)}
          </time>{/if}
        <CaretRightIcon class="shrink-0" />
      </button>
      <BotTopicRows {bot} />
    </div>
    <aside class="min-w-0 space-y-4 text-13">
      {#if !showForm}
        <section class="rounded-panel border bg-card p-4">
          <h2 class="mb-3 font-semibold">{$t('bots.config')}</h2>
          <dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-3 break-words [&>dt]:text-muted-foreground">
            <dt>{$t('clients.agentClient')}</dt>
            <dd>{dashboardClient(bot.client_type)?.displayName(bot.client_key) ?? bot.client_type}</dd>
            <dt>{$t('bots.model')}</dt>
            <dd class="min-w-0 font-mono text-xs">{bot.model}</dd>
            <dt>{$t('effort.title')}</dt>
            <dd>{bot.reasoning_effort ?? $t('effort.default')}</dd>
            <dt>{$t('bots.instructionsTab')}</dt>
            <dd class="min-w-0">
              {#if instructions.error}<ErrorToast message={instructions.error} retry={() => instructions.refetch()} />
              {:else if instructions.data?.trim()}
                <details>
                  <summary class="cursor-pointer list-none">
                    {$t('bots.custom')} <span class="float-right text-primary">{$t('bots.profileHint.view')}</span>
                  </summary>
                  <p class="mt-2 max-h-60 overflow-auto whitespace-pre-wrap">{instructions.data}</p>
                </details>
              {:else}{instructions.isPending ? '…' : $t('effort.default')}{/if}
            </dd>
          </dl>
        </section>
      {/if}
      <section class="rounded-panel border bg-card p-4">
        <h2 class="mb-2 font-semibold">{$t('bots.deliveries')}</h2>
        {#each deliveries as { label, path, query }}
          {@const rows = query.data?.filter(
            (row) => row.delivery_target_kind === 'bot' && row.delivery_target_id === id,
          )}
          {@const disabled = rows?.filter((row) => !row.enabled).length}
          {#if query.error}<ErrorToast message={query.error} retry={() => query.refetch()} />
          {:else}
            <button
              class="flex w-full items-center gap-3 py-2 hover:text-primary"
              onclick={() => navigate(path, { bot: id })}
            >
              <span class="text-muted-foreground">{$t(label)}</span>{rows?.length ?? '…'}
              {#if disabled}<span class="text-xs text-warning">{$t('bots.disabledCount', { n: disabled })}</span>{/if}
              <CaretRightIcon class="ml-auto" />
            </button>
          {/if}
        {/each}
      </section>
      <section class="rounded-panel border bg-card px-4 pt-4">
        <h2 class="mb-1 font-semibold">{$t('bots.management')}</h2>
        {#if !bot.archived_at}
          <div class="flex items-center gap-2 border-b py-3">
            <div class="flex-1">
              <h3 class="font-medium">{$t('bots.archive')}</h3>
              <p class="mt-1 text-xs text-muted-foreground">{$t(last ? 'bots.lastActive' : 'bots.archiveHint')}</p>
            </div>
            <Button size="xs" variant="outline" disabled={last} onclick={archive}>
              <ArchiveIcon />{$t('bots.archive')}
            </Button>
          </div>
        {/if}
        <div class="flex items-center gap-2 py-3">
          <div class="flex-1">
            <h3 class="font-medium">{$t('bots.deleteSection')}</h3>
            <p class="mt-1 text-xs text-muted-foreground">{$t('bots.deleteSectionDescription')}</p>
          </div>
          <Button size="xs" variant="ghost" class="text-destructive hover:text-destructive" onclick={remove}>
            <TrashIcon />{$t('bots.delete')}
          </Button>
        </div>
      </section>
      <p class="break-all text-xs text-muted-foreground">
        {#if bot.created_at}{$t('bots.createdOn', { date: date(bot.created_at) })} ·
        {/if}<span class="font-mono">{id}</span>
      </p>
    </aside>
  </div>
</section>
