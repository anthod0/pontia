<script lang="ts">
  import { topicDotClass } from '../../../components/bots/topicDot'
  import { untrack } from 'svelte'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { dashboardPath, navigate } from '$lib/navigation'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import type { Bot, BotEntry } from '../../../api/types'
  import { useDeviceRuntime } from '../../../device/context'
  import { topicListOptions } from '../../../features/bots/botTopicDetail.svelte'
  import { createTopicCommands } from '../../../features/bots/topicCommands.svelte'
  import BotRenameTopicDialog from '../../../components/bots/BotRenameTopicDialog.svelte'
  import MobileBotTopicSheet from './MobileBotTopicSheet.svelte'
  import { topicStatus, unpinnedStatus } from './topicStatus'

  let { bot, latest, scope }: { bot: Bot; scope?: string; latest?: BotEntry } = $props()
  const device = useDeviceRuntime()
  const stack = useMobileStack()!
  const botId = untrack(() => bot.bot_id)
  const query = createInfiniteQuery(
    () => topicListOptions(device, botId, 'open'),
    () => device.queryClient,
  )
  $effect(() => {
    if (query.isSuccess && query.hasNextPage && !query.isFetching) void query.fetchNextPage()
  })
  const topics = $derived(query.data?.pages.flatMap(page => page.topics) ?? [])
  const archived = createInfiniteQuery(
    () => ({
      ...topicListOptions(device, botId, 'archived'),
      enabled: query.isSuccess && !topics.length,
    }),
    () => device.queryClient,
  )
  const pinned = $derived(topics.filter(topic => topic.pinned))
  const status = $derived(unpinnedStatus(topics))
  let open = $state(false)
  const path = '/bots/' + encodeURIComponent(botId)
  const openView = (view: { topic?: string; message?: string }) => navigate(path, view, { scope })
  const commands = createTopicCommands(device, botId, () => scope ? scope + path : dashboardPath(path))
  const chat = {
    botId,
    ...commands,
    jumpTo: (message: string) => openView({ message }),
  }
</script>

{#snippet dot(state: ReturnType<typeof topicStatus>)}
  {#if state}
    <span role="img" aria-label={$t(state === 'running' ? 'common.running' : 'botTopics.todoShort')}
      class={[topicDotClass, state === 'running' ? 'bg-busy' : 'bg-primary']}></span>
  {/if}
{/snippet}

{#if topics.length || archived.data?.pages[0].topics.length}
  <button class="ml-2 flex min-h-11 min-w-11 items-center justify-end text-13 tabular-nums"
    aria-haspopup="dialog" aria-expanded={open} onclick={() => open = true}>
    <span class="sr-only">{$t('botTopics.namedTopics', { name: bot.name })}</span>
    <span class={['flex h-7 items-center gap-1 rounded-full px-1.5', topics.length ? 'min-w-10 justify-center bg-muted font-semibold text-heading' : 'px-2.5 opacity-60']}>
      {@render dot(status)}
      <span class="text-muted-foreground">#</span>
      {#if topics.length}{topics.length}{/if}
    </span>
  </button>
{/if}
{#if pinned.length}
  <nav aria-label={$t('botTopics.pinned')}
    class="no-scrollbar col-span-2 -mr-4 ml-14 flex gap-1.5 overflow-x-auto overscroll-x-contain pr-4 pb-2">
    {#each pinned as topic (topic.id)}
      <button class="flex h-8 max-w-48 shrink-0 items-center" onclick={() => void openView({ topic: topic.id })}>
        <span class="flex h-7 min-w-0 items-center gap-1 rounded-item bg-muted px-2.5 text-13 text-heading">
          <span class="text-muted-foreground">#</span>
          <span class="truncate">{topic.title}</span>
          {@render dot(topicStatus(topic))}
        </span>
      </button>
    {/each}
  </nav>
{/if}
<MobileBotTopicSheet bind:open {bot} {chat} {latest} onselect={topic => stack.back(() => void openView({ topic }))} />
{#if commands.renaming}<BotRenameTopicDialog chat={commands} topic={commands.renaming}/>{/if}
