<script lang="ts">
  import { untrack } from 'svelte'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { formatRelativeTime } from '$lib/format'
  import { dashboardPath } from '$lib/navigation'
  import { Input } from '$lib/components/ui/input'
  import { Button } from '$lib/components/ui/button'
  import type { Bot, BotTopicSummary } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { createTopicCommands } from '../../features/bots/topicCommands.svelte'
  import { openBotView } from '../../features/bots/topicRoute'
  import { managementTopics } from '../../features/bots/managementTopics.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import BotNewTopicButton from './BotNewTopicButton.svelte'
  import BotTopicActions from './BotTopicActions.svelte'
  import BotRenameTopicDialog from './BotRenameTopicDialog.svelte'

  let { bot }: { bot: Bot } = $props()
  const device = useDeviceRuntime()
  const botId = untrack(() => bot.bot_id)
  const commands = createTopicCommands(device, botId, () => dashboardPath('/bots/' + encodeURIComponent(botId)))
  const chat = { ...commands, jumpTo: (message: string) => openBotView(botId, { message }) }
  let search = $state('')
  let expanded = $state(false)
  const active = managementTopics(device, botId, 'open')
  const historyQuery = managementTopics(device, botId, 'archived')
  const error = $derived(active.query.error ?? historyQuery.query.error)
  const filter = $derived(search.trim().toLowerCase())
  const matches = (topic: BotTopicSummary) => topic.title.toLowerCase().includes(filter)
  function filterTopics(value: string) {
    search = value
    expanded = !!value.trim()
  }
  const results = $derived(active.rows.filter(matches))
  const history = $derived(historyQuery.rows.filter(matches))
  const groups = $derived([
    { label: 'botTopics.pinned', rows: results.filter((topic) => topic.pinned) },
    { label: 'botTopics.recent', rows: results.filter((topic) => !topic.pinned) },
  ] as const)
  function open(topic: string) {
    void openBotView(botId, { topic })
  }
</script>

{#snippet row(topic: BotTopicSummary)}
  {@const date = topic.archived_at ?? topic.last_activity_at}
  <BotTopicActions {chat} {topic} readonly={!!bot.archived_at} onopen={() => open(topic.id)}>
    {#snippet children(trigger)}
      <div
        class="group relative flex items-center gap-2 border-b border-border/60 px-3 py-2.5 hover:bg-muted/60 focus-within:bg-muted/60"
      >
        <button class="min-w-0 flex-1 text-left after:absolute after:inset-0" onclick={() => open(topic.id)}>
          <span
            class={[
              'flex items-center gap-1.5 font-medium',
              topic.archived_at ? 'text-muted-foreground' : 'text-heading',
            ]}
          >
            <span class="text-muted-foreground">#</span><span class="truncate">{topic.title}</span>
            {#if topic.pinned}<PushPinIcon class="size-3 shrink-0 text-muted-foreground" />{/if}
          </span>
          <span class="mt-0.5 block truncate pl-4 text-13 text-muted-foreground">
            {topic.latest_reply?.summary ?? topic.root_summary}
          </span>
        </button>
        <time
          class={[
            'shrink-0 text-xs text-muted-foreground',
            !bot.archived_at &&
              'group-hover:invisible group-focus-within:invisible group-has-[[aria-expanded=true]]:invisible',
          ]}
          datetime={date}
        >
          {formatRelativeTime(date, $currentLocale)}
        </time>
        {#if !bot.archived_at}<div
            class="pointer-events-none absolute right-2 flex items-center rounded-item bg-popover touch-target:relative touch-target:right-0 touch-target:pointer-events-auto touch-target:opacity-100 text-muted-foreground opacity-0 group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100 group-has-[[aria-expanded=true]]:opacity-100"
          >
            <div class="flex touch-target:hidden">
              {#if topic.archived_at}
                <Button size="xs" variant="ghost" onclick={() => commands.updateTopic(topic, { status: 'open' })}>
                  {$t('botTopics.reopen')}
                </Button>
              {:else}
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label={$t(topic.pinned ? 'botTopics.unpin' : 'botTopics.pin')}
                  onclick={() => commands.updateTopic(topic, { pinned: !topic.pinned })}
                >
                  <PushPinIcon />
                </Button>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label={$t('botTopics.rename')}
                  onclick={() => commands.rename(topic)}
                >
                  <PencilSimpleIcon />
                </Button>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label={$t('botTopics.archive')}
                  onclick={() => commands.updateTopic(topic, { status: 'archived' })}
                >
                  <ArchiveIcon />
                </Button>
              {/if}
            </div>
            {@render trigger()}
          </div>{/if}
      </div>
    {/snippet}
  </BotTopicActions>
{/snippet}

<div class="mt-6 mb-2 flex flex-wrap items-center gap-2">
  <h2 class="mr-auto font-semibold">
    {$t('botTopics.topics')}
    <span class="ml-1 text-xs font-normal text-muted-foreground">{active.rows.length + historyQuery.rows.length}</span>
  </h2>
  <Input
    type="search"
    bind:value={() => search, filterTopics}
    class="h-7 w-32 sm:w-48"
    aria-label={$t('bots.filterTopics')}
    placeholder={$t('bots.filterTopics')}
  />
  {#if !bot.archived_at}<BotNewTopicButton {botId} onopen={open} />{/if}
</div>
<div class="rounded-panel border bg-card p-1">
  {#if error}
    <ErrorToast
      message={error}
      retry={() => (active.query.error ? active.query.refetch() : historyQuery.query.refetch())}
    />
  {:else if active.query.isPending || historyQuery.query.isPending}<LoadingRows compact />
  {:else}
    {#each groups as group}
      {#if group.rows.length}
        <h3 class="pt-3 pb-1 px-3 text-xs font-medium text-muted-foreground">{$t(group.label)}</h3>
        {#each group.rows as topic (topic.id)}{@render row(topic)}{/each}
      {/if}
    {/each}
    {#if !results.length && !history.length}
      <p class="py-10 text-center text-muted-foreground">{$t(filter ? 'bots.noMatches' : 'bots.emptyTopics')}</p>
    {/if}
    {#if history.length}
      <div class="border-t border-dashed pt-1">
        <button
          class="flex w-full items-center gap-2 rounded-item px-3 py-2 text-13 text-muted-foreground hover:bg-muted"
          aria-expanded={expanded}
          onclick={() => (expanded = !expanded)}
        >
          <ArchiveIcon />{$t('botTopics.archived')}
          {history.length}
          <CaretRightIcon class={['ml-auto', expanded && 'rotate-90']} />
        </button>
        {#if expanded}
          {#each history as topic (topic.id)}{@render row(topic)}{/each}
        {/if}
      </div>
    {/if}
  {/if}
</div>
{#if commands.renaming}<BotRenameTopicDialog chat={commands} topic={commands.renaming} />{/if}
