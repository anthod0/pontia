<script lang="ts">
  import { untrack } from 'svelte'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import ChatCircleIcon from 'phosphor-svelte/lib/ChatCircleIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { formatRelativeTime } from '$lib/format'
  import { entryText, plainLine } from '$lib/botQuote'
  import { Button } from '$lib/components/ui/button'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import type { Bot, BotEntry, BotTopicSummary } from '../../../api/types'
  import { dashboardClient } from '../../../clients'
  import { useDeviceRuntime } from '../../../device/context'
  import { topicListOptions } from '../../../features/bots/botTopicDetail.svelte'
  import { openBotView } from '../../../features/bots/topicRoute'
  import BotAvatar from '../../../components/bots/BotAvatar.svelte'
  import BotActionItems from '../../../components/bots/BotActionItems.svelte'
  import BotNewTopicButton from '../../../components/bots/BotNewTopicButton.svelte'
  import ClientIcon from '../../../components/chat/ClientIcon.svelte'
  import BotTopicsSheet from './BotTopicsSheet.svelte'

  let { bot, latest, filter, edit, remove, reload, reloading }: {
    bot: Bot
    latest?: BotEntry
    filter: string
    edit: () => void
    remove: () => void
    reload: () => void
    reloading: boolean
  } = $props()
  const device = useDeviceRuntime()
  const botId = untrack(() => bot.bot_id)
  const preview = $derived(latest && 'content' in latest ? plainLine(latest.kind === 'peer_message' ? latest.content : entryText(latest)) : '')
  function list(kind: 'open' | 'archived') {
    const query = createInfiniteQuery(() => topicListOptions(device, botId, kind), () => device.queryClient)
    $effect(() => {
      if (query.isSuccess && query.hasNextPage && !query.isFetching) void query.fetchNextPage()
    })
    const rows = $derived(query.data?.pages.flatMap(page => page.topics) ?? [])
    return {
      query,
      get rows() { return rows },
      get count() { return rows.length + (query.hasNextPage ? '+' : '') },
    }
  }
  const active = list('open')
  const archived = list('archived')
  const error = $derived(active.query.error ?? archived.query.error)
  const byName = $derived(bot.name.toLowerCase().includes(filter))
  const matches = (topic: BotTopicSummary) => topic.title.toLowerCase().includes(filter)
  const rows = $derived(byName ? active.rows : [...active.rows, ...archived.rows].filter(matches))
  let sheet = $state<'open' | 'archived' | null>(null)
  function open(topic?: string) {
    void openBotView(botId, { topic })
  }
</script>

{#if byName || rows.length || error}
  <article class="flex min-w-0 flex-col rounded-panel border bg-card">
    <div class="flex items-start gap-3 px-5 pt-5 pb-4">
      <button class="flex min-w-0 flex-1 items-start gap-3 text-left" onclick={() => open()}>
        <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-11" />
        <span class="min-w-0">
          <span class="block truncate font-semibold text-heading">{bot.name}</span>
          {#if bot.description}<span class="mt-0.5 line-clamp-2 text-13 text-muted-foreground">{bot.description}</span>{/if}
          <span class="mt-2 flex items-center gap-1.5 text-xs text-muted-foreground">
            <ClientIcon clientType={bot.client_type} clientKey={bot.client_key} class="size-3.5 shrink-0" />
            {dashboardClient(bot.client_type)?.displayName(bot.client_key) ?? bot.client_type} · <span class="truncate font-mono">{bot.model}</span>
            {#if bot.reasoning_effort} · {bot.reasoning_effort}{/if}
          </span>
        </span>
      </button>
      <div class="flex shrink-0 text-muted-foreground">
        <Button size="icon-xs" variant="ghost" aria-label={$t('bots.edit')} onclick={edit}><PencilSimpleIcon /></Button>
        <Menu.Root>
          <Menu.Trigger>
            {#snippet child({ props })}
              <Button {...props} size="icon-xs" variant="ghost" aria-label={$t('bots.actions')}><DotsThreeIcon /></Button>
            {/snippet}
          </Menu.Trigger>
          <Menu.Content align="end">
            <BotActionItems {edit} {remove} {reload} {reloading}>
              {#snippet item(action, children)}
                <Menu.Item disabled={action.disabled} variant={action.destructive ? 'destructive' : 'default'} onSelect={action.select}>
                  {@render children()}
                </Menu.Item>
              {/snippet}
              {#snippet separator()}<Menu.Separator />{/snippet}
            </BotActionItems>
          </Menu.Content>
        </Menu.Root>
      </div>
    </div>
    <div class="mx-4 flex-1 border-t py-2 text-13">
      <button class="flex h-8 w-full items-center gap-2 rounded-item px-1.5 text-left hover:bg-muted" onclick={() => open()}>
        <ChatCircleIcon class="size-4 shrink-0 text-muted-foreground" />
        <span class="shrink-0 font-medium text-heading">{$t('schedule.mainChat')}</span>
        <span class="flex-1 truncate text-muted-foreground">{preview}</span>
        {#if latest}<time class="shrink-0 text-xs text-muted-foreground" datetime={latest.created_at}>{formatRelativeTime(latest.created_at, $currentLocale)}</time>{/if}
      </button>
      {#if error}
        <ErrorToast message={error} retry={() => active.query.error ? active.query.refetch() : archived.query.refetch()} />
      {:else if active.query.isPending}
        <LoadingRows compact />
      {:else}
        {#each rows.slice(0, 3) as topic (topic.id)}
          {@const date = topic.archived_at ?? topic.last_activity_at}
          <button class="flex h-8 w-full items-center gap-2 rounded-item px-1.5 text-left hover:bg-muted" onclick={() => open(topic.id)}>
            <span class="w-4 text-center text-muted-foreground">#</span>
            <span class="truncate">{topic.title}</span>
            {#if topic.pinned}<PushPinIcon class="size-3 shrink-0 text-muted-foreground" />{/if}
            <time class="ml-auto shrink-0 text-xs text-muted-foreground" datetime={date}>{formatRelativeTime(date, $currentLocale)}</time>
          </button>
        {:else}
          <p class="px-1.5 py-2 text-muted-foreground">{$t('bots.emptyTopics')}</p>
        {/each}
      {/if}
    </div>
    <footer class="flex flex-wrap items-center gap-2 border-t px-5 py-3 text-13">
      {#if active.query.data}
        <button class="flex items-center gap-0.5 font-medium hover:text-primary" onclick={() => sheet = 'open'}>
          {$t('bots.allTopics', { n: active.count })}<CaretRightIcon class="size-3" />
        </button>
      {/if}
      {#if archived.rows.length}
        <button class="text-muted-foreground hover:text-heading" onclick={() => sheet = 'archived'}>{$t('botTopics.archived')} {archived.count}</button>
      {/if}
      <div class="ml-auto flex gap-2">
        <BotNewTopicButton {botId} onopen={open} />
        <Button size="sm" onclick={() => open()}>{$t('bots.openChat')}</Button>
      </div>
    </footer>
  </article>
{/if}
{#if sheet}
  <BotTopicsSheet {bot} topics={active.rows} archived={archived.rows} count={active.count}
    initialSearch={byName ? '' : filter} showArchived={sheet === 'archived' || (!byName && archived.rows.some(matches))} onclose={() => sheet = null} />
{/if}
