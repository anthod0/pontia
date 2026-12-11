<script lang="ts">
  import BotTopicNavSkeleton from './BotTopicNavSkeleton.svelte'
  import { page } from '$app/state'
  import { slide } from 'svelte/transition'
  import { prefersReducedMotion } from 'svelte/motion'
  import { untrack } from 'svelte'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import PushPinSimpleIcon from 'phosphor-svelte/lib/PushPinSimpleIcon'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import { useDeviceRuntime } from '../../device/context'
  import { botTopicView } from '../../features/bots/topicRoute'
  import { createBotTopicDetail, topicListOptions } from '../../features/bots/botTopicDetail.svelte'
  import { allSidebarTopics } from '../../features/bots/sidebarTopics.svelte'
  import BotTopicNavRow from './BotTopicNavRow.svelte'
  import { focusAdjacentTopic, navigationTopics } from '../../features/bots/topicNavigation'
  let { botId, href, scope, active, expanded = true, flyout = false, pinned = false, onpin, onselect }: {
    botId: string
    href: string
    scope?: string
    active: boolean
    expanded?: boolean
    flyout?: boolean
    pinned?: boolean
    onpin?: () => void
    onselect?: () => void
  } = $props()
  const COLLAPSED_ROWS = 4
  const listId = $props.id()
  const device = useDeviceRuntime()
  const view = $derived(active ? botTopicView(page.url.searchParams) : null)
  const topics = createInfiniteQuery(() => ({ ...topicListOptions(device, botId, 'open'), enabled: expanded }), () => device.queryClient)
  const loaded = $derived(topics.data?.pages.flatMap(page => page.topics) ?? [])
  const all = $derived(!flyout && allSidebarTopics.current)
  const detail = createBotTopicDetail(device, untrack(() => botId), () => view?.topic && !loaded.some(t => t.id === view.topic) ? view.topic : null)
  const rows = $derived(navigationTopics(loaded, all ? Infinity : COLLAPSED_ROWS, loaded.find(t => t.id === view?.topic) ?? detail.topic))
  const overflow = $derived(loaded.length > COLLAPSED_ROWS || topics.hasNextPage)
  let scroller = $state<HTMLElement>()
  $effect(() => {
    if (all && expanded && topics.hasNextPage && !topics.isFetching && !topics.isError) void topics.fetchNextPage()
  })
  // Keeps the current topic in view when it is opened from outside the sidebar.
  $effect(() => {
    if (!all || !scroller || !view?.topic || !rows.length) return
    const row = scroller.querySelector('[aria-current="page"]')
    if (!row) return
    const box = scroller.getBoundingClientRect()
    const target = row.getBoundingClientRect()
    if (target.top < box.top) scroller.scrollTop += target.top - box.top
    else if (target.bottom > box.bottom) scroller.scrollTop += target.bottom - box.bottom
  })
  export function canExpand() {
    return rows.length > 0
  }
  function openStream() {
    onselect?.()
    return navigate('/bots/' + encodeURIComponent(botId), undefined, {scope, preserveSidePanel:true})
  }
</script>
{#snippet topicList()}
  <Sidebar.MenuSub id={listId} class={flyout ? 'ml-0 mr-px border-0 px-0' : 'mr-px ml-5 border-l-transparent pr-0 pl-2'} onkeydown={focusAdjacentTopic}>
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
    <div class="topic-list">
      <div bind:this={scroller} class="max-h-[min(24rem,50svh)] overflow-y-auto overscroll-contain">
        <div class="relative">
          {@render topicList()}
          <!-- The tree line ends in the pin centred on the last topic row. -->
          <span aria-hidden="true" class={['pointer-events-none absolute top-0 bottom-[17px] left-[21px] w-px touch-target:bottom-6', pinned ? 'bg-primary' : 'bg-sidebar-border']}></span>
          {#if onpin}
            {@const label = pinned ? $t('botTopics.unpinTree') : $t('botTopics.pinTree')}
            <Tooltip.Root>
              <Tooltip.Trigger>
                {#snippet child({ props })}
                  <button {...props} type="button" aria-label={label} onclick={onpin}
                    class={['absolute bottom-[17px] left-[21.5px] flex size-[18px] -translate-x-1/2 translate-y-1/2 items-center justify-center rounded-full bg-sidebar outline-hidden transition-colors hover:bg-sidebar-accent hover:ring-1 hover:ring-sidebar-border focus-visible:ring-2 focus-visible:ring-sidebar-ring touch-target:bottom-6 touch-target:after:absolute touch-target:after:-inset-[5px]', pinned ? 'text-primary' : 'text-muted-foreground/70 hover:text-sidebar-accent-foreground']}>
                    <PushPinSimpleIcon weight={pinned ? 'fill' : 'regular'} class="size-3" />
                  </button>
                {/snippet}
              </Tooltip.Trigger>
              <Tooltip.Content side="right">{label}</Tooltip.Content>
            </Tooltip.Root>
          {/if}
        </div>
      </div>
      {#if overflow}
        <div class="mr-px ml-5 translate-x-px border-l border-transparent pb-0.5 pl-2 group-data-[collapsible=icon]:hidden">
          <button type="button" aria-controls={listId} aria-expanded={all} onclick={() => { allSidebarTopics.current = !all }}
            class="flex h-[26px] w-full -translate-x-px items-center gap-1 rounded-field px-2 text-xs text-muted-foreground outline-hidden hover:bg-sidebar-accent/50 hover:text-sidebar-accent-foreground focus-visible:ring-2 focus-visible:ring-sidebar-ring touch-target:min-h-11">
            {all ? $t('botTopics.showFewer') : $t('botTopics.showAll', { count: topics.hasNextPage ? `${loaded.length}+` : loaded.length })}
            <CaretDownIcon class={['size-3 transition-transform', all && 'rotate-180']} />
          </button>
        </div>
      {/if}
    </div>
  </div>
{/if}
<style>
  @media (prefers-reduced-motion: no-preference) {
    .topic-list { transition: opacity 120ms ease-out; }
    @starting-style { .topic-list { opacity: 0.4; } }
  }
</style>
