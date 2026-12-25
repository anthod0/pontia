<script lang="ts">
  import { untrack } from 'svelte'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { formatRelativeTime } from '$lib/format'
  import { dashboardPath } from '$lib/navigation'
  import * as Sheet from '$lib/components/ui/sheet'
  import { Input } from '$lib/components/ui/input'
  import { Button } from '$lib/components/ui/button'
  import type { Bot, BotTopicSummary } from '../../../api/types'
  import { useDeviceRuntime } from '../../../device/context'
  import { createTopicCommands } from '../../../features/bots/topicCommands.svelte'
  import { openBotView } from '../../../features/bots/topicRoute'
  import BotAvatar from '../../../components/bots/BotAvatar.svelte'
  import BotNewTopicButton from '../../../components/bots/BotNewTopicButton.svelte'
  import BotTopicActions from '../../../components/bots/BotTopicActions.svelte'
  import BotRenameTopicDialog from '../../../components/bots/BotRenameTopicDialog.svelte'

  let { bot, topics, archived, count, initialSearch, showArchived, onclose }: {
    bot: Bot
    topics: BotTopicSummary[]
    archived: BotTopicSummary[]
    count: string
    initialSearch: string
    showArchived: boolean
    onclose: () => void
  } = $props()
  const botId = untrack(() => bot.bot_id)
  const commands = createTopicCommands(useDeviceRuntime(), botId, () => dashboardPath('/bots/' + encodeURIComponent(botId)))
  const chat = { ...commands, jumpTo: (message: string) => openBotView(botId, { message }) }
  let search = $state(untrack(() => initialSearch))
  let expanded = $state(untrack(() => showArchived))
  let archiveButton = $state<HTMLButtonElement>()
  $effect(() => {
    if (showArchived && archiveButton) archiveButton.scrollIntoView({ block: 'start' })
  })
  const filter = $derived(search.trim().toLowerCase())
  const matches = (topic: BotTopicSummary) => topic.title.toLowerCase().includes(filter)
  function filterTopics(value: string) {
    search = value
    expanded = !!value.trim()
  }
  const results = $derived(topics.filter(matches))
  const history = $derived(archived.filter(matches))
  const groups = $derived([
    { label: 'botTopics.pinned', rows: results.filter(topic => topic.pinned) },
    { label: 'botTopics.recent', rows: results.filter(topic => !topic.pinned) },
  ] as const)
  function open(topic: string) {
    void openBotView(botId, { topic })
  }
</script>

{#snippet row(topic: BotTopicSummary)}
  {@const date = topic.archived_at ?? topic.last_activity_at}
  <BotTopicActions {chat} {topic}>
    {#snippet children(trigger)}
      <div class="group relative flex items-center gap-2 rounded-item px-3 py-2.5 hover:bg-muted/60 focus-within:bg-muted/60">
        <button class="min-w-0 flex-1 text-left after:absolute after:inset-0" onclick={() => open(topic.id)}>
          <span class={['flex items-center gap-1.5 font-medium', topic.archived_at ? 'text-muted-foreground' : 'text-heading']}>
            <span class="text-muted-foreground">#</span><span class="truncate">{topic.title}</span>
            {#if topic.pinned}<PushPinIcon class="size-3 shrink-0 text-muted-foreground" />{/if}
          </span>
          <span class="mt-0.5 block truncate pl-4 text-13 text-muted-foreground">{topic.latest_reply?.summary ?? topic.root_summary}</span>
        </button>
        <time class="shrink-0 text-xs text-muted-foreground group-hover:invisible group-focus-within:invisible group-has-[[aria-expanded=true]]:invisible" datetime={date}>{formatRelativeTime(date, $currentLocale)}</time>
        <div class="pointer-events-none absolute right-2 flex items-center rounded-item bg-popover text-muted-foreground opacity-0 group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100 group-has-[[aria-expanded=true]]:opacity-100">
          {#if topic.archived_at}
            <Button size="xs" variant="ghost" onclick={() => commands.updateTopic(topic, { status: 'open' })}>{$t('botTopics.reopen')}</Button>
          {:else}
            <Button size="icon-xs" variant="ghost" aria-label={$t(topic.pinned ? 'botTopics.unpin' : 'botTopics.pin')}
              onclick={() => commands.updateTopic(topic, { pinned: !topic.pinned })}><PushPinIcon /></Button>
            <Button size="icon-xs" variant="ghost" aria-label={$t('botTopics.rename')} onclick={() => commands.rename(topic)}><PencilSimpleIcon /></Button>
          {/if}
          {@render trigger()}
        </div>
      </div>
    {/snippet}
  </BotTopicActions>
{/snippet}

<Sheet.Root open onOpenChange={value => { if (!value) onclose() }}>
  <Sheet.Content class="gap-0 data-[side=right]:sm:max-w-[480px]">
    <div class="flex items-center gap-3 px-6 pt-6 pr-12">
      <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-10" />
      <div class="min-w-0">
        <Sheet.Title class="truncate text-lg">{$t('botTopics.namedTopics', { name: bot.name })}</Sheet.Title>
        <Sheet.Description>{$t('bots.allTopics', { n: count })}</Sheet.Description>
      </div>
    </div>
    <div class="flex items-center gap-2 border-b px-6 py-4">
      <Input type="search" bind:value={() => search, filterTopics} class="h-8" aria-label={$t('bots.filterTopics')} placeholder={$t('bots.filterTopics')} />
      <BotNewTopicButton {botId} onopen={open} />
    </div>
    <div class="min-h-0 flex-1 overflow-y-auto px-3 pb-6">
      {#each groups as group}
        {#if group.rows.length}
          <h3 class="mt-5 mb-1 px-3 text-xs font-medium text-muted-foreground">{$t(group.label)}</h3>
          {#each group.rows as topic (topic.id)}{@render row(topic)}{/each}
        {/if}
      {/each}
      {#if !results.length && !history.length}
        <p class="py-10 text-center text-muted-foreground">{$t(filter ? 'bots.noMatches' : 'bots.emptyTopics')}</p>
      {/if}
      {#if history.length}
        <div class="mt-4 border-t border-dashed pt-2">
          <button bind:this={archiveButton} class="flex w-full items-center gap-2 rounded-item px-3 py-2 text-13 text-muted-foreground hover:bg-muted"
            aria-expanded={expanded} onclick={() => expanded = !expanded}>
            <ArchiveIcon />{$t('botTopics.archived')} {history.length}
            <CaretRightIcon class={['ml-auto', expanded && 'rotate-90']} />
          </button>
          {#if expanded}
            {#each history as topic (topic.id)}{@render row(topic)}{/each}
          {/if}
        </div>
      {/if}
    </div>
    {#if commands.renaming}<BotRenameTopicDialog chat={commands} topic={commands.renaming} />{/if}
  </Sheet.Content>
</Sheet.Root>
