<script lang="ts">
  import { page } from '$app/state'
  import { slide } from 'svelte/transition'
  import { prefersReducedMotion } from 'svelte/motion'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import { untrack } from 'svelte'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import ListBulletsIcon from 'phosphor-svelte/lib/ListBulletsIcon'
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
  function hasTopics() {
    return rows.length > 0
  }
  export function canExpand() {
    return topics.isPending || hasTopics()
  }
  function select(params: Record<string,string>) {
    onselect?.()
    return navigate('/bots/' + encodeURIComponent(botId), params, {scope, preserveSidePanel:true})
  }
  const rowClass = 'relative h-[30px] gap-1.5 text-13 data-active:font-semibold'
</script>
{#snippet topicList()}
  <Sidebar.MenuSub class={flyout ? 'mx-0 gap-0 border-0 px-0' : 'mr-0 ml-5 gap-0 pr-0 pl-2'} onkeydown={focusAdjacentTopic}>
    {#if flyout}
      <Sidebar.MenuSubItem><Sidebar.MenuSubButton {href} class={rowClass} isActive={view?.mode === 'stream'} onclick={event => {event.preventDefault(); void select({})}}>{$t('botTopics.stream')}</Sidebar.MenuSubButton></Sidebar.MenuSubItem>
    {/if}
    {#each rows as topic (topic.id)}
      <BotTopicNavRow {topic} {href} {scope} active={view?.topic === topic.id} {onselect}/>
    {/each}
    {#if first}
      <Sidebar.MenuSubItem>
        <Sidebar.MenuSubButton href={href + '?view=topics'} class={rowClass + ' data-[size=md]:text-13 font-normal text-muted-foreground hover:text-heading data-active:text-heading'} isActive={view?.mode === 'list'} aria-current={view?.mode === 'list' ? 'page' : undefined}
        onclick={event => {event.preventDefault(); void select({view:'topics'})}}>
        <span class="flex w-[1ch] shrink-0 justify-center"><ListBulletsIcon class="size-[13px] shrink-0"/></span><span>{$t('botTopics.allTopics')}</span>
        </Sidebar.MenuSubButton>
      </Sidebar.MenuSubItem>
    {/if}
  </Sidebar.MenuSub>
{/snippet}
{#if flyout}
  {@render topicList()}
{:else if expanded && canExpand()}
  <div out:slide={{ duration: prefersReducedMotion.current ? 0 : 180 }}>
    {#if topics.isPending && !hasTopics()}
      <div role="status" aria-label={$t('common.loading')} class="ml-5 border-l border-sidebar-border py-0.5 pl-4">
        {#each ['w-2/3', 'w-1/2'] as width}
          <div class="flex h-[30px] items-center" aria-hidden="true">
            <Skeleton class={width + ' h-2 bg-sidebar-foreground/10 motion-reduce:animate-none'}/>
          </div>
        {/each}
      </div>
    {:else}
      <div class="topic-list">{@render topicList()}</div>
    {/if}
  </div>
{/if}
<style>
  @media (prefers-reduced-motion: no-preference) {
    .topic-list { transition: opacity 120ms ease-out; }
    @starting-style { .topic-list { opacity: 0.4; } }
  }
</style>
