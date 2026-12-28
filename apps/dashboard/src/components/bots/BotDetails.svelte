<script module lang="ts">
  import type { Snippet } from 'svelte'
  import type { Bot } from '../../api/types'

  export type BotDetailsProps = {
    bot: Bot
    profile: Snippet
    actions: Snippet
    configuration: Snippet
    automation: Snippet
    management: Snippet
  }
</script>

<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import DesktopBotDetails from '../../views/desktop/bots/DesktopBotDetails.svelte'
  import MobileBotDetails from '../../views/mobile/bots/MobileBotDetails.svelte'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import ChatCircleIcon from 'phosphor-svelte/lib/ChatCircleIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import { Button } from '$lib/components/ui/button'
  import { t, currentLocale } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { dashboardClient } from '../../clients'
  import { useDeviceRuntime } from '../../device/context'
  import { openBotView } from '../../features/bots/topicRoute'
  import { scheduleList } from '../../features/schedules/queries'
  import { triggerList } from '../../features/triggers/queries'
  import BotEditSheet, { type BotEditSection } from './BotEditSheet.svelte'
  import BotClientSummary from './BotClientSummary.svelte'

  let {
    bot,
    last,
    menu,
    archive,
    remove,
  }: { bot: Bot; last: boolean; menu: Snippet<[Bot]>; archive: () => void; remove: () => void } =
    $props()
  let editing = $state<BotEditSection>()
  const edit = (section: BotEditSection = 'profile') => (editing = section)
  const device = useDeviceRuntime()
  const id = $derived(bot.bot_id)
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
  const Layout = $derived(isMobileShell() ? MobileBotDetails : DesktopBotDetails)
</script>

<Layout {bot}>
  {#snippet profile()}
    <div class="flex items-center gap-2">
      <h1 class="truncate text-xl md:text-2xl font-semibold text-heading">{bot.name}</h1>
      {#if bot.archived_at}<span class="shrink-0 rounded-chip bg-muted px-2 py-1 text-xs">
          {$t('botTopics.archived')}
        </span>{/if}
    </div>
    {#if bot.description}<p class="mt-1 break-words text-muted-foreground">{bot.description}</p>{/if}
    <div class="mt-1.5"><BotClientSummary {bot} /></div>
    {#if bot.archived_at}
      <p class="mt-2 flex items-center gap-2 text-13 text-muted-foreground">
        <ArchiveIcon class="shrink-0" />{$t('bots.archivedOn', { date: date(bot.archived_at) })} · {$t('bots.readOnly')}
      </p>
    {/if}
  {/snippet}

  {#snippet actions()}
    {#if bot.archived_at}
      <Button variant="outline" onclick={chat}><ChatCircleIcon />{$t('bots.viewChat')}</Button>
      <Button onclick={archive}>{$t('bots.unarchive')}</Button>
    {:else}
      <Button variant="outline" onclick={() => edit()}><PencilSimpleIcon />{$t('common.edit')}</Button>
      <Button onclick={chat}><ChatCircleIcon />{$t('bots.openChat')}</Button>
    {/if}
    {@render menu(bot)}
  {/snippet}

  {#snippet configuration()}
    <div class="mb-3 flex items-center justify-between">
      <h2 class="font-semibold">{$t('bots.config')}</h2>
      {#if !bot.archived_at}
        <Button size="xs" variant="ghost" aria-label={$t('bots.editConfig')} class="-mr-2 text-muted-foreground max-md:h-11" onclick={() => edit('runtime')}>
          <PencilSimpleIcon />{$t('common.edit')}
        </Button>
      {/if}
    </div>
    <dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-3 break-words [&>dt]:text-muted-foreground">
      <dt>{$t('clients.agentClient')}</dt>
      <dd>{dashboardClient(bot.client_type)?.displayName(bot.client_key) ?? bot.client_type}</dd>
      <dt>{$t('bots.model')}</dt>
      <dd class="min-w-0 font-mono text-xs">{bot.model}</dd>
      <dt>{$t('effort.title')}</dt>
      <dd>{bot.reasoning_effort ?? $t('effort.default')}</dd>
      <dt>{$t('bots.instructions')}</dt>
      <dd class="min-w-0">
        {#if instructions.error}<ErrorToast message={instructions.error} retry={() => instructions.refetch()} />
        {:else if bot.archived_at}
          {#if instructions.data?.trim()}
            <details>
              <summary class="cursor-pointer list-none">
                {$t('bots.custom')} <span class="float-right text-primary">{$t('bots.profileHint.view')}</span>
              </summary>
              <p class="mt-2 max-h-60 overflow-auto whitespace-pre-wrap">{instructions.data}</p>
            </details>
          {:else}{instructions.isPending ? '…' : $t('effort.default')}{/if}
        {:else}
          <button class="flex w-full items-center gap-2 text-left hover:text-primary"
            onclick={() => edit('instructions')}>
            {#if instructions.data?.trim()}{$t('bots.custom')}
              <span class="text-muted-foreground">· {$t('bots.lines', { count: instructions.data.trim().split('\n').length })}</span>
            {:else}{instructions.isPending ? '…' : $t('effort.default')}{/if}
            <CaretRightIcon class="ml-auto text-muted-foreground" />
          </button>
        {/if}
      </dd>
    </dl>
  {/snippet}

  {#snippet automation()}
    <h2 class="mb-2 font-semibold">{$t('schedule.automation')}</h2>
    {#each deliveries as { label, path, query }}
      {@const rows = query.data?.filter(
        (row) => row.delivery_target_kind === 'bot' && row.delivery_target_id === id,
      )}
      {@const disabled = rows?.filter((row) => !row.enabled).length}
      {#if query.error}<ErrorToast message={query.error} retry={() => query.refetch()} />
      {:else}
        <button
          class="flex w-full items-center gap-3 py-2 max-md:min-h-11 hover:text-primary"
          onclick={() => navigate(path, { bot: id })}
        >
          <span class="text-muted-foreground">{$t(label)}</span>{rows?.length ?? '…'}
          {#if disabled}<span class="text-xs text-warning">{$t('bots.disabledCount', { n: disabled })}</span>{/if}
          <CaretRightIcon class="ml-auto" />
        </button>
      {/if}
    {/each}
  {/snippet}

  {#snippet management()}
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
  {/snippet}
</Layout>

{#if editing && !bot.archived_at}
  <BotEditSheet {bot} section={editing} onclose={() => (editing = undefined)} />
{/if}
