<script lang="ts">
  import { page } from '$app/state'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import BotRouteTopicDialog from './BotRouteTopicDialog.svelte'
  import { Button } from '$lib/components/ui/button'
  import { dashboardPath } from '$lib/navigation'
  import { t } from '$lib/i18n'
  import { useDeviceRuntime } from '../../device/context'
  import { createBotList } from '../../features/bots/botDirectory.svelte'
  import { useTopicColumn } from '../../features/bots/topicColumn.svelte'
  import BotAllTopicsButton from './BotAllTopicsButton.svelte'
  import BotOpenTopics from './BotOpenTopics.svelte'
  import BotTopicNavRow from './BotTopicNavRow.svelte'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { botTopicView } from '../../features/bots/topicRoute'
  import { focusAdjacentTopic } from '../../features/bots/topicNavigation'

  let { handle }: { handle?: string } = $props()
  let topicBotId = $state<string>()
  const column = useTopicColumn()
  const device = useDeviceRuntime()
  const query = createBotList(device)
  const bots = $derived(query.data ?? [])
  const sources = $state<Record<string, BotOpenTopics | undefined>>({})
  const rows = $derived(bots.flatMap(bot =>
    (sources[bot.bot_id]?.topics() ?? []).map(topic => ({ bot, topic }))
  ).sort((a, b) => Number(b.topic.pinned) - Number(a.topic.pinned)
    || Date.parse(b.topic.last_activity_at) - Date.parse(a.topic.last_activity_at)))
  const view = $derived(botTopicView(page.url.searchParams))
  const scope = $derived(handle ? '/' + handle : undefined)
</script>

<nav aria-label={$t('botTopics.column')} class="sticky top-0 flex h-svh w-(--topic-column-width) shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground">
  <header class="flex h-14 shrink-0 items-center gap-2 border-b border-sidebar-border px-3">
    <h2 class="flex-1 text-sm font-semibold">{$t('botTopics.topics')}</h2>
    <BotAllTopicsButton botId={page.params.botId} {scope} />
    <Button size="icon-sm" variant="outline" class="size-7" aria-label={$t('bots.createTopic')} title={$t('bots.createTopic')}
      disabled={!page.params.botId} onclick={() => topicBotId = page.params.botId}>
      <PlusIcon />
    </Button>
    <Button size="icon-sm" variant="outline" class="size-7" aria-label={$t('botTopics.reattach')} title={$t('botTopics.reattach')} onclick={() => column.setDetached(false)}>
      <CaretLeftIcon />
    </Button>
  </header>
  <div class="min-h-0 overflow-y-auto">
    {#each bots as bot (bot.bot_id)}
      <BotOpenTopics {bot} bind:this={sources[bot.bot_id]}/>
    {/each}
    {#if rows.length}
      <Sidebar.MenuSub class="ml-0 mr-px border-0 px-2 py-1" onkeydown={focusAdjacentTopic}>
        {#each rows as { bot, topic } (topic.id)}
          {@const path = '/bots/' + encodeURIComponent(bot.bot_id)}
          <BotTopicNavRow {topic} {bot} {scope} href={scope ? scope + path : dashboardPath(path)}
            active={page.params.botId === bot.bot_id && view.topic === topic.id}/>
        {/each}
      </Sidebar.MenuSub>
    {:else if query.isSuccess && bots.every(bot => sources[bot.bot_id]?.loaded())}
      <p role="status" class="px-3 py-4 text-sm text-muted-foreground">{$t('botTopics.emptyActive')}</p>
    {/if}
  </div>
</nav>

<BotRouteTopicDialog bind:topicBotId {scope} />
