<script lang="ts">
  import BotTopicNavSkeleton from './BotTopicNavSkeleton.svelte'
  import { page } from '$app/state'
  import { dashboardPath } from '$lib/navigation'
  import { t } from '$lib/i18n'
  import { useDeviceRuntime } from '../../device/context'
  import { createBotList } from '../../features/bots/botDirectory.svelte'
  import BotOpenTopics from './BotOpenTopics.svelte'
  import BotTopicNavRow from './BotTopicNavRow.svelte'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { botTopicView } from '../../features/bots/topicRoute'
  let { handle }: {handle?: string} = $props()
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
    {#each bots as bot (bot.bot_id)}
      <BotOpenTopics {bot} bind:this={sources[bot.bot_id]}/>
    {/each}
    {#if rows.length}
      <Sidebar.MenuSub class="ml-0 mr-px border-0 px-2 py-1">
        {#each rows as { bot, topic } (topic.id)}
          {@const path = '/bots/' + encodeURIComponent(bot.bot_id)}
          <BotTopicNavRow {topic} {bot} {scope} href={scope ? scope + path : dashboardPath(path)}
            active={(!handle || handle === page.params.handle) && page.params.botId === bot.bot_id && view.topic === topic.id}/>
        {/each}
      </Sidebar.MenuSub>
    {:else if query.isPending || bots.some(bot => sources[bot.bot_id]?.pending())}
      <div class="px-2 py-1"><BotTopicNavSkeleton showIcon /></div>
    {:else if query.isSuccess && bots.every(bot => sources[bot.bot_id]?.loaded())}
      <p role="status" class="px-3 py-4 text-sm text-muted-foreground">{$t('botTopics.emptyActive')}</p>
    {/if}
