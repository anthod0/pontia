<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import LockSimpleIcon from 'phosphor-svelte/lib/LockSimpleIcon'
  import { Button } from '$lib/components/ui/button'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import FileDropZone from '../../../components/chat/FileDropZone.svelte'
  import { errorAlert, messageSkeleton, composerSkeleton } from '../CoworkPresentation.svelte'
  import TopicLayout from '../TopicLayout.svelte'
  import Composer from '../Composer.svelte'
  import MessageRow from '../MessageRow.svelte'
  import { createChannelFeed } from '../channelFeed.svelte'
  import { channelViewport } from '../channelViewport'
  import { useCowork } from '../context'
  import type { FeedChange, createTeamSession } from '../teamSession.svelte'
  import type { ChannelSummary, Team, TeamSnapshot, TopicDetail } from '../types'

  let { team, topicId, session, snapshot, jump }: {
    team: Team
    topicId: string
    session: ReturnType<typeof createTeamSession>
    snapshot: TeamSnapshot
    jump: (parent: ChannelSummary, message: string) => void
  } = $props()
  const access = useCowork()
  const lifetime = new AbortController()
  const channelFeed = untrack(() => createChannelFeed(access, team.id, topicId, lifetime.signal))
  let feed: HTMLElement
  let detail = $state.raw<TopicDetail>()
  const viewport = channelViewport(channelFeed, () => feed, () => detail && !detail.topic.archived_at ? 0 : undefined, lifetime.signal, () => !feed?.closest('[inert]'), 'top')
  let error = $state('')
  let version = 0
  const source = $derived(detail?.topic.parent_message_id)
  function jumpToSource() {
    if (detail && source) jump(detail.parent_channel, source)
  }
  async function load() {
    const request = ++version
    try {
      const result = await access.api.topic(team.id, topicId, lifetime.signal)
      if (request === version && !lifetime.signal.aborted) {
        detail = result
        error = ''
      }
    } catch (cause) {
      if (request === version && !lifetime.signal.aborted) error = String(cause)
    }
  }
  async function refresh(change?: FeedChange) {
    await Promise.all([load(), viewport.refresh(change)])
  }
  onMount(() => {
    void Promise.all([load(), channelFeed.refresh()]).then(() => viewport.position(true))
    const stop = session.subscribe(topicId, change => {
      if (change.full || change.changedMessages.includes(detail?.topic.opening_message_id ?? '')) void load()
      void viewport.refresh(change)
    })
    return () => { lifetime.abort(); stop() }
  })
  $effect(() => {
    if (detail?.topic.parent_message_id) {
      const id = detail.topic.parent_message_id
      return session.subscribe(detail.topic.parent_channel_id, change => {
        if (change.full || change.changedMessages.includes(id)) void load()
      })
    }
  })
</script>

<svelte:document onvisibilitychange={viewport.markVisible} />
<Tooltip.Provider>
  <div class="flex h-full min-h-0 flex-col">
    <TopicLayout mobile {team} {detail} reload={load} jump={source ? jumpToSource : undefined} creatorName={snapshot.members.find(m => m.user_id === detail?.topic.created_by)?.display_name ?? 'Member'}>
      {#snippet heading()}
        <h1 class="mobile-glass flex h-11 min-w-0 items-center gap-2 rounded-chip px-4 text-lg font-semibold text-heading">
          {#if detail?.topic.archived_at}<LockSimpleIcon class="shrink-0" />{/if}
          <span class="truncate">{detail?.topic.name ?? 'Topic'}</span>
        </h1>
      {/snippet}
      {#if error || channelFeed.error}{@render errorAlert(error || channelFeed.error, refresh)}{/if}
      <div class="min-h-0 flex-1 space-y-3 overflow-auto py-2" bind:this={feed} onscroll={viewport.markVisible}>
        {#if detail}
          {@const opening = channelFeed.messages.find(m => m.id === detail?.topic.opening_message_id) ?? detail.opening_message}
          <section class="rounded-panel border bg-card p-3">
            <MessageRow message={opening} {team} {snapshot} {channelFeed} {refresh} externalOpening={source === opening.id}
              channelId={source === opening.id ? detail.topic.parent_channel_id : topicId} />
            {#if source}<Button variant="ghost" class="min-h-11" onclick={jumpToSource}>Jump to message</Button>{/if}
          </section>
          {#if channelFeed.hasOlder}<Button variant="ghost" disabled={channelFeed.loadingOlder} onclick={viewport.older}>Load earlier replies</Button>{/if}
          {#each channelFeed.messages.filter(m => m.id !== opening.id) as message (message.id)}
            <MessageRow {message} {team} channelId={topicId} {snapshot} {channelFeed} {refresh} />
          {/each}
        {:else if !error}<section class="rounded-panel border bg-card p-3">{@render messageSkeleton('Loading topic…', 'opening')}</section>{/if}
      </div>
      {#snippet composer()}
        {#if detail}
          <div class="-mx-1 -mb-4 pb-[max(.5rem,env(safe-area-inset-bottom))]">
            <FileDropZone>
              <Composer mobile channelId={topicId} teamId={team.id} members={snapshot} onlineUserIds={snapshot.online_user_ids} label={detail.topic.name} refresh={viewport.refresh} />
            </FileDropZone>
          </div>
        {:else if !error}<div class="-mx-1 -mb-4 pb-[max(.5rem,env(safe-area-inset-bottom))]">{@render composerSkeleton(true)}</div>{/if}
      {/snippet}
    </TopicLayout>
  </div>
</Tooltip.Provider>
