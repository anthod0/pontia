<script lang="ts">
  import { page } from '$app/state'
  import { untrack } from 'svelte'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import * as Sidebar from '$lib/components/ui/sidebar'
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
  let { botId, href, scope, active, flyout = false, onselect }: {botId: string; href: string; scope?: string; active: boolean; flyout?: boolean; onselect?: () => void} = $props()
  const device = useDeviceRuntime()
  const view = $derived(active ? botTopicView(page.url.searchParams) : null)
  const topics = createInfiniteQuery(() => topicListOptions(device, botId, 'open'), () => device.queryClient)
  const first = $derived(topics.data?.pages[0])
  const hasTopics = $derived(!!first && first.open_count + first.archived_count > 0)
  const detail = createBotTopicDetail(device, untrack(() => botId), () => view?.topic && !first?.topics.some(t => t.id === view.topic) ? view.topic : null)
  const rows = $derived(navigationTopics(first?.topics ?? [], 4, first?.topics.find(t => t.id === view?.topic) ?? detail.topic))
  function select(params: Record<string,string>) {
    onselect?.()
    return navigate('/bots/' + encodeURIComponent(botId), params, {scope, preserveSidePanel:true})
  }
  const commands = createTopicCommands(device, untrack(() => botId), () => href)
  const actions = {...commands, jumpTo: (id: string) => select({message:id})}
  const rowClass = 'relative h-[30px] gap-1.5 rounded-item text-13 data-active:font-semibold data-active:before:absolute data-active:before:inset-y-1.5 data-active:before:left-0 data-active:before:w-[3px] data-active:before:rounded-full data-active:before:bg-heading'
  function arrows(event: KeyboardEvent) {
    if (!['ArrowUp','ArrowDown'].includes(event.key) || !(event.target instanceof HTMLAnchorElement)) return
    const links = [...(event.currentTarget as HTMLElement).querySelectorAll('a')]
    const next = links[links.indexOf(event.target) + (event.key === 'ArrowDown' ? 1 : -1)]
    if (next) {event.preventDefault(); next.focus()}
  }
</script>
{#if hasTopics || rows.length || flyout}
  <Sidebar.MenuSub class={flyout ? 'mx-0 gap-0 border-0 px-0' : 'mr-0 ml-5 gap-0 pr-0 pl-2'} onkeydown={arrows}>
    {#if flyout}
      <Sidebar.MenuSubItem><Sidebar.MenuSubButton {href} class={rowClass} isActive={view?.mode === 'stream'} onclick={event => {event.preventDefault(); void select({})}}>{$t('botTopics.stream')}</Sidebar.MenuSubButton></Sidebar.MenuSubItem>
    {/if}
    {#each rows as topic (topic.id)}
      <Sidebar.MenuSubItem class="group/topic relative">
        <BotTopicActions chat={actions} {topic}>
          {#snippet children(trigger)}
            <Sidebar.MenuSubButton href={href + '?' + new URLSearchParams({topic:topic.id})} class={rowClass + ' pr-7'} isActive={view?.topic === topic.id}
              aria-current={view?.topic === topic.id ? 'page' : undefined} onclick={event => {event.preventDefault(); void select({topic:topic.id})}}>
              <span class="text-muted-foreground">#</span><span class="truncate">{topic.title}</span>
              {#if topic.pinned}<PushPinIcon class="size-3! text-muted-foreground"/>{/if}
              <span class="absolute right-2 flex group-hover/topic:invisible group-focus-within/topic:invisible"><TopicActivity {topic}/></span>
            </Sidebar.MenuSubButton>
            <div class="absolute top-1/2 right-1 -translate-y-1/2 opacity-0 group-hover/topic:opacity-100 group-focus-within/topic:opacity-100">{@render trigger()}</div>
          {/snippet}
        </BotTopicActions>
      </Sidebar.MenuSubItem>
    {/each}
    {#if hasTopics && first}
      <Sidebar.MenuSubItem><Sidebar.MenuSubButton href={href + '?view=topics'} class={rowClass} isActive={view?.mode === 'list'} aria-current={view?.mode === 'list' ? 'page' : undefined}
        onclick={event => {event.preventDefault(); void select({view:'topics'})}}>
        <span class="flex-1">{$t('botTopics.allTopics')}</span><span class="text-xs text-muted-foreground">{first.open_count}</span><CaretRightIcon class="size-3!"/>
      </Sidebar.MenuSubButton></Sidebar.MenuSubItem>
    {/if}
  </Sidebar.MenuSub>
{/if}
{#if commands.renaming}<BotRenameTopicDialog chat={commands} topic={commands.renaming}/>{/if}
