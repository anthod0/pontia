<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { Button } from '$lib/components/ui/button'
  import { errorAlert, messageSkeleton, composerSkeleton } from './CoworkPresentation.svelte'
  import { createChannelFeed } from './channelFeed.svelte'
  import { channelViewport } from './channelViewport'
  import { useCowork } from './context'
  import type { FeedChange, createTeamSession } from './teamSession.svelte'
  import type { Team, TeamSnapshot, TopicDetail, ChannelSummary } from './types'
  import MessageRow from './MessageRow.svelte'
  import TopicLayout from './TopicLayout.svelte'
  import Composer from './Composer.svelte'

  let {team, channel, snapshot, topicId, subscribe}: {
    team: Team; channel: ChannelSummary; snapshot: TeamSnapshot; topicId: string
    subscribe: ReturnType<typeof createTeamSession>['subscribe']
  } = $props()
  const access = useCowork()
  const controller = new AbortController()
  let feed: HTMLElement
  const channelFeed = untrack(() => createChannelFeed(access, team.id, topicId, controller.signal))
  let detail = $state.raw<TopicDetail>()
  const viewport = channelViewport(channelFeed, () => feed, () => detail && !detail.topic.archived_at ? 0 : undefined, controller.signal, () => true, 'top')
  let error = $state('')
  let generation = 0
  const parentPath = $derived('/teams/' + team.slug + '/c/' + channel.id)
  const source = $derived(detail?.topic.parent_message_id)
  const backPath = $derived(parentPath + (source ? '#message-' + source : (detail?.topic.archived_at ? '?status=closed' : '') + '#topic-' + topicId))
  async function loadDetail() {
    const version = ++generation
    try {
      const result = await access.api.topic(team.id, topicId, controller.signal)
      if (version !== generation || controller.signal.aborted) return
      if (result.topic.parent_channel_id !== channel.id) {
        await goto('/teams/' + team.slug + '/c/' + result.topic.parent_channel_id + '/t/' + topicId + page.url.hash, {replaceState:true})
        return
      }
      detail = result
      error = ''
    } catch (cause) {
      if (!controller.signal.aborted && version === generation) error = String(cause)
    }
  }
  async function refresh(change?: FeedChange) {
    await Promise.all([loadDetail(), viewport.refresh(change)])
  }
  onMount(() => {
    const anchor = page.url.hash.startsWith('#message-') ? page.url.hash.slice(9) : undefined
    void Promise.all([loadDetail(), channelFeed.refresh(undefined, anchor)]).then(() => viewport.position(true, anchor))
    const stop = subscribe(topicId, change => {
      if (change.full || change.changedMessages.includes(detail?.topic.opening_message_id ?? '')) void loadDetail()
      void viewport.refresh(change)
    })
    const stopParent = subscribe(channel.id, (change) => {
      const opening = detail?.topic.opening_message_id
      if (opening && opening === source && !change.full &&
          (change.changedMessages.includes(opening) || (!change.changedMessages.length && change.throughSeq === undefined))) {
        void loadDetail()
      }
    })
    return () => { controller.abort(); stop(); stopParent() }
  })
  function escape(event: KeyboardEvent) {
    if (event.key === 'Escape' && !event.defaultPrevented && !document.querySelector('[role="dialog"]') && !document.querySelector('[role="menu"]')) void goto(backPath)
  }
</script>

<svelte:window onkeydown={escape} />
<svelte:document onvisibilitychange={viewport.markVisible} />
<main class="flex min-w-0 flex-1 flex-col bg-surface">
  <TopicLayout {team} {detail} reload={loadDetail} jump={source ? () => goto(backPath) : undefined}>
    {#snippet heading()}
      <Button variant="ghost" size="sm" href={backPath}>Back</Button>
      <h1 class="flex-1 truncate font-semibold">{channel.kind === 'channel' ? '# ' : ''}{channel.name} / {detail?.topic.name ?? 'Topic'}</h1>
    {/snippet}
    <div class="min-h-0 flex-1 overflow-auto p-5" bind:this={feed} onscroll={viewport.markVisible}>
      <div class="mx-auto grid max-w-3xl gap-4">
        {#if error || channelFeed.error}{@render errorAlert(error || channelFeed.error, () => refresh())}{/if}
        {#if detail}
          {@const opening = channelFeed.messages.find(m => m.id === detail?.topic.opening_message_id) ?? detail.opening_message}
          <section class="rounded-panel border bg-card p-4">
            <MessageRow message={opening} externalOpening={source === opening.id} {team} channelId={source === opening.id ? channel.id : topicId} {snapshot} {channelFeed} {refresh}/>
            {#if source}<a class="mt-2 inline-block text-xs text-primary" href={backPath}>Jump to message</a>{/if}
          </section>
          {#if channelFeed.hasOlder}<Button variant="ghost" onclick={viewport.older}>Load earlier replies</Button>{/if}
          {#each channelFeed.messages.filter(m => m.id !== opening.id) as message (message.id)}
            <MessageRow {message} {team} channelId={topicId} {snapshot} {channelFeed} {refresh} />
          {/each}
        {:else if !error}<section class="rounded-panel border bg-card p-4">{@render messageSkeleton('Loading topic…', 'opening')}</section>{/if}
      </div>
    </div>
    {#snippet composer()}
      {#if detail}<div class="px-8 pb-5"><Composer channelId={topicId} teamId={team.id} members={snapshot} onlineUserIds={snapshot.online_user_ids} label={detail.topic.name} refresh={viewport.refresh} /></div>{:else if !error}<div class="px-8 pb-5">{@render composerSkeleton()}</div>{/if}
    {/snippet}
  </TopicLayout>
</main>
