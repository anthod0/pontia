<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { page } from '$app/state'
  import TopicFilter from './TopicFilter.svelte'
  import { Button } from '$lib/components/ui/button'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { errorAlert, emptyState, loadingState } from './CoworkPresentation.svelte'
  import { useCowork } from './context'
  import type { Team, ChannelSummary, TopicPage, TopicStatus, TopicListItem } from './types'
  import type { createTeamSession } from './teamSession.svelte'

  let {team, channel, subscribe, takeInitialFeed}: {team: Team; channel: ChannelSummary; takeInitialFeed: ReturnType<typeof createTeamSession>["takeInitialFeed"]; subscribe: ReturnType<typeof createTeamSession>['subscribe']} = $props()
  const {api} = useCowork()
  const path = $derived('/teams/' + team.slug + '/c/' + channel.id + '/t/')
  let rows = $state.raw<TopicListItem[]>([])
  let status = $state<TopicStatus>('open')
  let cursor = $state<string | null>(null)
  let loading = $state(true)
  let error = $state('')
  let controller: AbortController
  async function load(more = false, anchor = '', first?: TopicPage) {
    controller?.abort()
    controller = new AbortController()
    const {signal} = controller
    loading = true
    error = ''
    try {
      const targetSize = more ? 0 : rows.length
      const topics = more ? [...rows] : []
      let next = more ? cursor : null
      do {
        const batch = first ?? await api.topics(team.id, channel.id, signal, next ?? undefined, status)
        topics.push(...batch.topics)
        first = undefined
        next = batch.next_cursor
      } while (next && (topics.length < targetSize || (anchor && !topics.some(t => t.id === anchor))))
      if (signal.aborted) return
      rows = topics
      cursor = next
      if (anchor) { await tick(); document.getElementById('topic-' + anchor)?.scrollIntoView({block:'center'}) }
    } catch (cause) { if (!signal.aborted) error = String(cause) }
    finally { if (!signal.aborted) loading = false }
  }
  onMount(() => {
    status = page.url.searchParams.get('status') === 'closed' ? 'closed' : 'open'
    const first = takeInitialFeed(channel.id)
    void load(false, page.url.hash.startsWith('#topic-') ? page.url.hash.slice(7) : '', first && 'topics' in first && status === 'open' ? first : undefined)
    const stop = subscribe(channel.id, () => {void load()})
    return () => { controller.abort(); stop() }
  })
</script>

<main class="flex min-w-0 flex-1 flex-col bg-surface">
  <header class="flex h-14 shrink-0 items-center gap-3 border-b bg-card px-5">
    <h1 class="font-semibold">{channel.name}</h1><span class="flex-1 truncate text-sm text-muted-foreground">{channel.topic}</span>
    <TopicFilter {status} select={next => { status = next; rows = []; cursor = null; void load() }} />
    <Button size="sm" href={path + 'new'}>New topic</Button>
  </header>
  <div class="min-h-0 flex-1 overflow-auto p-5"><div class="mx-auto max-w-3xl">
    {#if error}{@render errorAlert(error, () => load())}{/if}
    {#each rows as topic (topic.id)}
      {@const preview = topic.latest_reply?.body ?? topic.opening_preview}
      <a id={'topic-' + topic.id} class="grid grid-cols-[1fr_auto] gap-x-4 border-b px-3 py-2 hover:bg-muted target:bg-primary/10" href={path + topic.id}>
        <strong class="truncate text-sm">{topic.name}</strong><MessageTime value={topic.latest_reply?.created_at ?? topic.created_at} class="text-xs text-muted-foreground" />
        <span class="col-span-2 truncate text-xs text-muted-foreground">{preview === null ? 'Message deleted' : preview || 'Attachment'}</span>
      </a>
    {/each}
    {#if loading && !rows.length}{@render loadingState('Loading topics…')}
    {:else if !rows.length && !error}{@render emptyState(status === 'open' ? 'No open topics' : 'No closed topics')}{/if}
    {#if cursor}<Button variant="ghost" disabled={loading} onclick={() => load(true)}>Load more topics</Button>{/if}
  </div></div>
</main>
