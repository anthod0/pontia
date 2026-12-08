<script lang="ts">
  import { page } from '$app/state'
  import { SvelteMap } from 'svelte/reactivity'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import BotRouteTopicDialog from './BotRouteTopicDialog.svelte'
  import { Button } from '$lib/components/ui/button'
  import { dashboardPath } from '$lib/navigation'
  import { t } from '$lib/i18n'
  import { useDeviceRuntime } from '../../device/context'
  import { createBotList } from '../../features/bots/botDirectory.svelte'
  import { useTopicColumn } from '../../features/bots/topicColumn.svelte'
  import BotTopicTree from './BotTopicTree.svelte'

  let { handle }: { handle?: string } = $props()
  let topicBotId = $state<string>()
  const column = useTopicColumn()
  const device = useDeviceRuntime()
  const query = createBotList(device)
  const bots = $derived(device.botOrder.sorted(query.data ?? []))
  const counts = new SvelteMap<string, number>()
  const total = $derived(bots.reduce((sum, bot) => sum + (counts.get(bot.bot_id) ?? 0), 0))
  const scope = $derived(handle ? '/' + handle : undefined)
</script>

<nav aria-label={$t('botTopics.column')} class="sticky top-0 flex h-svh w-(--topic-column-width) shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground">
  <header class="flex h-14 shrink-0 items-center gap-2 border-b border-sidebar-border px-3">
    <h2 class="flex-1 text-sm font-semibold">{$t('botTopics.topics')} <span class="text-xs font-normal text-muted-foreground">· {$t('botTopics.active')} {total}</span></h2>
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
      {@const path = '/bots/' + encodeURIComponent(bot.bot_id)}
      <section class="border-b border-sidebar-border px-2 pb-2">
        <BotTopicTree botId={bot.bot_id} columnBot={bot} active={page.params.botId === bot.bot_id}
          href={scope ? scope + path : dashboardPath(path)} {scope} oncount={n => counts.set(bot.bot_id, n)}/>
      </section>
    {/each}
  </div>
</nav>

<BotRouteTopicDialog bind:topicBotId {scope} />
