<script lang="ts">
  import { page } from '$app/state'
  import { slide } from 'svelte/transition'
  import { prefersReducedMotion } from 'svelte/motion'
  import { untrack } from 'svelte'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { formatRelativeTime } from '$lib/format'
  import type { Bot } from '../../api/types'
  import BotAvatar from './BotAvatar.svelte'
  import { currentLocale, t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import BotNewTopicButton from './BotNewTopicButton.svelte'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import { useDeviceRuntime } from '../../device/context'
  import { createTopicCommands } from '../../features/bots/topicCommands.svelte'
  import { botTopicView } from '../../features/bots/topicRoute'
  import { createBotTopicDetail, topicListOptions } from '../../features/bots/botTopicDetail.svelte'
  import { navigationTopics } from '../../features/bots/topicNavigation'
  import BotRenameTopicDialog from './BotRenameTopicDialog.svelte'
  import BotTopicActions from './BotTopicActions.svelte'
  import TopicActivity from './TopicActivity.svelte'
  let { botId, href, scope, active, columnBot, oncount, flyout = false, onselect }: {
    botId: string
    href: string
    scope?: string
    active: boolean
    columnBot?: Bot
    oncount?: (count: number) => void
    flyout?: boolean
    onselect?: () => void
  } = $props()
  const device = useDeviceRuntime()
  const view = $derived(active ? botTopicView(page.url.searchParams) : null)
  const topics = createInfiniteQuery(() => topicListOptions(device, botId, 'open'), () => device.queryClient)
  const first = $derived(topics.data?.pages[0])
  const showAllTopics = $derived(first && (!columnBot || first.open_count > 0))
  const detail = createBotTopicDetail(device, untrack(() => botId), () => !columnBot && view?.topic && !first?.topics.some(t => t.id === view.topic) ? view.topic : null)
  $effect(() => { if (first) oncount?.(first.open_count) })
  $effect(() => {
    if (columnBot && topics.hasNextPage && !topics.isFetching && !topics.isError) void topics.fetchNextPage()
  })
  const rows = $derived(columnBot
    ? topics.data?.pages.flatMap(page => page.topics) ?? []
    : navigationTopics(first?.topics ?? [], 4, first?.topics.find(t => t.id === view?.topic) ?? detail.topic))
  function select(params: Record<string,string>) {
    onselect?.()
    return navigate('/bots/' + encodeURIComponent(botId), params, {scope, preserveSidePanel:true})
  }
  const commands = createTopicCommands(device, untrack(() => botId), () => href)
  const actions = {...commands, jumpTo: (id: string) => select({message:id})}
  const rowClass = 'relative h-[30px] gap-1.5 text-13 data-active:font-semibold'
  function arrows(event: KeyboardEvent) {
    if (!['ArrowUp','ArrowDown'].includes(event.key) || !(event.target instanceof HTMLAnchorElement)) return
    const links = [...(event.currentTarget as HTMLElement).querySelectorAll('a')]
    const next = links[links.indexOf(event.target) + (event.key === 'ArrowDown' ? 1 : -1)]
    if (next) {event.preventDefault(); next.focus()}
  }
</script>
{#if columnBot}
  <div class="sticky top-0 z-10 flex h-9 items-center bg-sidebar">
    <a {href} class="flex min-w-0 flex-1 items-center gap-2 rounded-item px-2 py-1 text-13 hover:bg-sidebar-accent" onclick={event => {event.preventDefault(); void select({})}}>
      <BotAvatar class="size-5" shape={columnBot.avatar_shape} color={columnBot.avatar_color}/>
      <strong class="truncate">{columnBot.name}</strong><span class="text-xs text-muted-foreground">{first?.open_count}</span>
    </a>
    {#if first && !first.open_count}<BotNewTopicButton {botId} onopen={id => select({topic:id})}/>{/if}
  </div>
  {#if topics.isError}
    <button class="px-2 text-xs" onclick={() => topics.isFetchNextPageError ? topics.fetchNextPage() : topics.refetch()}>{$t('common.retry')}</button>
  {:else if first?.open_count === 0}
    <p class="px-2 py-1 text-xs text-muted-foreground">{$t('botTopics.emptyActive')}</p>
  {/if}
{/if}
{#snippet topicList()}
  <Sidebar.MenuSub class={flyout || columnBot ? 'mx-0 gap-0 border-0 px-0' : 'mr-0 ml-5 gap-0 pr-0 pl-2'} onkeydown={arrows}>
    {#if flyout}
      <Sidebar.MenuSubItem><Sidebar.MenuSubButton {href} class={rowClass} isActive={view?.mode === 'stream'} onclick={event => {event.preventDefault(); void select({})}}>{$t('botTopics.stream')}</Sidebar.MenuSubButton></Sidebar.MenuSubItem>
    {/if}
    {#each rows as topic (topic.id)}
      <Sidebar.MenuSubItem class="group/topic relative">
        <BotTopicActions sidebar chat={actions} {topic}>
          {#snippet children(trigger)}
            <Sidebar.MenuSubButton href={href + '?' + new URLSearchParams({topic:topic.id})} class={rowClass + ' peer/menu-button touch-target:min-h-11 touch-target:pr-11' + (columnBot ? '' : ' pr-7')} isActive={view?.topic === topic.id}
              aria-current={view?.topic === topic.id ? 'page' : undefined} onclick={event => {event.preventDefault(); void select({topic:topic.id})}}>
              <span class="text-muted-foreground">#</span><span class="truncate">{topic.title}</span>
              {#if topic.pinned}<PushPinIcon class="size-3! text-muted-foreground"/>{/if}
              {#if columnBot}
                <span class="ml-auto flex shrink-0 items-center gap-2">
                  <TopicActivity {topic}/>
                  <time class="text-xs text-muted-foreground transition-opacity group-hover/topic:opacity-0 group-has-[:focus-visible]/topic:opacity-0 group-has-[[aria-expanded=true]]/topic:opacity-0" datetime={topic.last_activity_at}>{formatRelativeTime(topic.last_activity_at, $currentLocale)}</time>
                </span>
              {:else}
                <span class="absolute right-1 touch-target:right-11 flex w-5 justify-center transition-opacity group-hover/topic:opacity-0 group-has-[:focus-visible]/topic:opacity-0 group-has-[[aria-expanded=true]]/topic:opacity-0"><TopicActivity {topic}/></span>
              {/if}
            </Sidebar.MenuSubButton>
            {@render trigger()}
          {/snippet}
        </BotTopicActions>
      </Sidebar.MenuSubItem>
    {/each}
    {#if showAllTopics && first}
      <Sidebar.MenuSubItem>
        <Sidebar.MenuSubButton href={href + '?view=topics'} class={rowClass} isActive={view?.mode === 'list'} aria-current={view?.mode === 'list' ? 'page' : undefined}
        onclick={event => {event.preventDefault(); void select({view:'topics'})}}>
        <span class="flex-1">{$t('botTopics.allTopics')}</span>{#if !columnBot}<span class="text-xs text-muted-foreground">{first.open_count}</span>{/if}<CaretRightIcon class="size-3!"/>
        </Sidebar.MenuSubButton>
      </Sidebar.MenuSubItem>
    {/if}
  </Sidebar.MenuSub>
{/snippet}
{#if showAllTopics || rows.length || flyout}
  {#if flyout || columnBot}
    {@render topicList()}
  {:else}
    <div transition:slide|global={{ duration: prefersReducedMotion.current ? 0 : 200 }}>
      {@render topicList()}
    </div>
  {/if}
{/if}
{#if commands.renaming}<BotRenameTopicDialog chat={commands} topic={commands.renaming}/>{/if}
