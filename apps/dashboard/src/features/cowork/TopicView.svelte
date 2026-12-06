<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import { errorAlert, loadingState } from './CoworkPresentation.svelte'
  import { createChannelFeed } from './channelFeed.svelte'
  import { channelViewport } from './channelViewport'
  import { useCowork } from './context'
  import type { FeedChange, createTeamSession } from './teamSession.svelte'
  import type { Team, TeamSnapshot, TopicDetail, ChannelSummary } from './types'
  import MessageRow from './MessageRow.svelte'
  import Composer from './Composer.svelte'

  let {team, channel, snapshot, topicId, subscribe}: {
    team: Team; channel: ChannelSummary; snapshot: TeamSnapshot; topicId: string
    subscribe: ReturnType<typeof createTeamSession>['subscribe']
  } = $props()
  const access = useCowork()
  const controller = new AbortController()
  let feed: HTMLElement
  const channelFeed = untrack(() => createChannelFeed(access, team.id, topicId, controller.signal))
  const viewport = channelViewport(channelFeed, () => feed, () => 0, controller.signal, () => true, 'top')
  let detail = $state.raw<TopicDetail>()
  let error = $state('')
  let renaming = $state(false)
  let name = $state('')
  let generation = 0
  const parentPath = $derived('/teams/' + team.slug + '/c/' + channel.id)
  const source = $derived(detail?.topic.parent_message_id)
  const backPath = $derived(parentPath + (source ? '#message-' + source : '#topic-' + topicId))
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
      if (opening && opening === source && (!change.changedMessages.length || change.changedMessages.includes(opening))) {
        void loadDetail()
      }
    })
    return () => { controller.abort(); stop(); stopParent() }
  })
  async function rename(event: SubmitEvent) {
    event.preventDefault()
    try {
      await access.api.editChannel(team.id, topicId, {name: name.trim()})
      renaming = false
      await loadDetail()
    } catch (cause) { toast.error(String(cause)) }
  }
  function escape(event: KeyboardEvent) {
    if (event.key === 'Escape' && !event.defaultPrevented && !renaming && !document.querySelector('[role="menu"]')) void goto(backPath)
  }
</script>

<svelte:window onkeydown={escape} />
<svelte:document onvisibilitychange={viewport.markVisible} />
<main class="flex min-w-0 flex-1 flex-col bg-surface">
  <header class="flex h-14 shrink-0 items-center gap-3 border-b bg-card px-5">
    <Button variant="ghost" size="sm" href={backPath}>Back</Button>
    <h1 class="flex-1 truncate font-semibold">{channel.kind === 'channel' ? '# ' : ''}{channel.name} / {detail?.topic.name ?? 'Topic'}</h1>
    {#if detail}<DropdownMenu.Root>
      <DropdownMenu.Trigger aria-label="Topic actions"><DotsThreeIcon /></DropdownMenu.Trigger>
      <DropdownMenu.Content align="end">
        {#if team.role === 'owner' || detail.topic.created_by === access.userId}
          <DropdownMenu.Item onSelect={() => {name = detail!.topic.name; renaming = true}}>Rename</DropdownMenu.Item>
        {/if}
        <DropdownMenu.Item onSelect={() => navigator.clipboard.writeText(page.url.origin + page.url.pathname).then(() => toast.success('Link copied'), e => toast.error(String(e)))}>Copy link</DropdownMenu.Item>
        {#if source}<DropdownMenu.Item onSelect={() => goto(backPath)}>Jump to message</DropdownMenu.Item>{/if}
      </DropdownMenu.Content>
    </DropdownMenu.Root>{/if}
  </header>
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
      {:else if !error}{@render loadingState('Loading topic…')}{/if}
    </div>
  </div>
  {#if detail}<div class="px-8 pb-5"><Composer channelId={topicId} teamId={team.id} members={snapshot} onlineUserIds={snapshot.online_user_ids} label={detail.topic.name} refresh={viewport.refresh} /></div>{/if}
</main>
<Dialog.Root bind:open={renaming}><Dialog.Content aria-describedby={undefined}>
  <Dialog.Header><Dialog.Title>Rename topic</Dialog.Title></Dialog.Header>
  <form class="grid gap-3" onsubmit={rename}><Input aria-label="Topic title" required maxlength={100} bind:value={name} />
    <Button type="submit" disabled={!name.trim()}>Save</Button></form>
</Dialog.Content></Dialog.Root>
