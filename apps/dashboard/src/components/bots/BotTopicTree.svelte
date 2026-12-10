<script lang="ts">
  import BotTopicNavSkeleton from './BotTopicNavSkeleton.svelte'
  import { page } from '$app/state'
  import { slide } from 'svelte/transition'
  import { prefersReducedMotion } from 'svelte/motion'
  import { untrack } from 'svelte'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { useDeviceRuntime } from '../../device/context'
  import { botTopicView } from '../../features/bots/topicRoute'
  import { createBotTopicDetail, topicListOptions } from '../../features/bots/botTopicDetail.svelte'
  import BotTopicNavRow from './BotTopicNavRow.svelte'
  import { focusAdjacentTopic, navigationTopics } from '../../features/bots/topicNavigation'
  let { botId, href, scope, active, expanded = true, flyout = false, onselect }: {
    botId: string
    href: string
    scope?: string
    active: boolean
    expanded?: boolean
    flyout?: boolean
    onselect?: () => void
  } = $props()
  const device = useDeviceRuntime()
  const view = $derived(active ? botTopicView(page.url.searchParams) : null)
  const topics = createInfiniteQuery(() => ({ ...topicListOptions(device, botId, 'open'), enabled: expanded }), () => device.queryClient)
  const first = $derived(topics.data?.pages[0])
  const detail = createBotTopicDetail(device, untrack(() => botId), () => view?.topic && !first?.topics.some(t => t.id === view.topic) ? view.topic : null)
  const rows = $derived(navigationTopics(first?.topics ?? [], 4, first?.topics.find(t => t.id === view?.topic) ?? detail.topic))
  export function canExpand() {
    return rows.length > 0
  }
  function openStream() {
    onselect?.()
    return navigate('/bots/' + encodeURIComponent(botId), undefined, {scope, preserveSidePanel:true})
  }
</script>
{#snippet topicList()}
  <Sidebar.MenuSub class={flyout ? 'ml-0 mr-px border-0 px-0' : 'mr-px ml-5 pr-0 pl-2'} onkeydown={focusAdjacentTopic}>
    {#if flyout}
      <Sidebar.MenuSubItem><Sidebar.MenuSubButton {href} class="relative h-[30px] gap-1.5 text-13" isActive={view?.mode === 'stream'} onclick={event => {event.preventDefault(); void openStream()}}>{$t('botTopics.stream')}</Sidebar.MenuSubButton></Sidebar.MenuSubItem>
    {/if}
    {#if flyout && topics.isPending && !rows.length}
      <Sidebar.MenuSubItem><BotTopicNavSkeleton /></Sidebar.MenuSubItem>
    {/if}
    {#each rows as topic (topic.id)}
      <BotTopicNavRow {topic} {href} {scope} active={view?.topic === topic.id} {onselect}/>
    {/each}
  </Sidebar.MenuSub>
{/snippet}
{#if flyout}
  {@render topicList()}
{:else if expanded && canExpand()}
  <div out:slide={{ duration: prefersReducedMotion.current ? 0 : 180 }}>
    <div class="topic-list">{@render topicList()}</div>
  </div>
{/if}
<style>
  @media (prefers-reduced-motion: no-preference) {
    .topic-list { transition: opacity 120ms ease-out; }
    @starting-style { .topic-list { opacity: 0.4; } }
  }
</style>
