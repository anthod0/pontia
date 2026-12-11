<script lang="ts">
  import { showCoworkError } from './errorToast'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import type { TeamPresence } from './presence.svelte'
  import type { Team, TeamSnapshot, ChannelSummary } from './types'
  import MessageRow from './MessageRow.svelte'
  import * as Popover from '$lib/components/ui/popover'

  import { emptyState, errorAlert, messageSkeleton, composerSkeleton } from './CoworkPresentation.svelte'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import * as Item from '$lib/components/ui/item'
  import * as Avatar from '$lib/components/ui/avatar'
  import { createChannelFeed } from './channelFeed.svelte'
  import { channelViewport } from './channelViewport'
  import type { createTeamSession, FeedChange } from './teamSession.svelte'
  import { onMount, untrack } from 'svelte'
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { Button } from '$lib/components/ui/button'
  import { useCowork } from './context'
  import InviteDialog from './InviteDialog.svelte'
  import ChannelSettings from './ChannelSettings.svelte'
  import { slide } from 'svelte/transition'
  import { linear } from 'svelte/easing'
  import { prefersReducedMotion } from 'svelte/motion'
  import { IsMobile } from '$lib/hooks/is-mobile.svelte'
  import MembersPanel, { humanAvatar } from './MembersPanel.svelte'
  import Composer from './Composer.svelte'
  import MyBotsDialog from './MyBotsDialog.svelte'

  const access = useCowork()
  let {
    team,
    channel,
    snapshot,
    presence,
    channelId = channel?.id,
    loadingError = false,
    takeInitialFeed,
    subscribe,
    calibrate,
    onUpdated,
  }: {
    team?: Team
    channel?: ChannelSummary
    channelId?: string
    snapshot?: TeamSnapshot
    presence?: TeamPresence
    loadingError?: boolean
    takeInitialFeed?: ReturnType<typeof createTeamSession>["takeInitialFeed"]
    subscribe: (cid: string, callback: (change: FeedChange) => void) => () => void
    onUpdated: (updated: ChannelSummary) => void
    calibrate: (unscoped?: boolean) => Promise<void>
  } = $props()
  const myId = $derived(access.userId)
  const member = (id: string | null) => snapshot?.members.find((m) => m.user_id === id)
  const peer = $derived(member(channel?.peer_user_id ?? null))
  const title = $derived(
    channel?.kind === 'dm' ? (peer?.display_name ?? channel.peer_user_id ?? 'Member') : '# ' + (channel?.name ?? ''),
  )
  const hasBot = $derived(snapshot?.bots.some((b) => b.owner_user_id === myId))
  const invited = $derived(team?.role !== 'owner' || (snapshot?.members.length ?? 0) > 1)
  let dismissed = $state(false)
  let inviteOpen = $state(false)
  let botsOpen = $state(false)
  let busy = $state(false)
  const narrow = new IsMobile()
  const panel = $derived(page.url.searchParams.get('members'))
  const showSettings = $derived(panel === 'settings' && team?.role !== 'member' && (!channel || channel.kind === 'channel'))
  const showMembers = $derived(!showSettings && (panel === '1' || (!narrow.current && panel !== '0')))
  let feed: HTMLElement
  const lifetime = new AbortController()
  const channelFeed = untrack(() => {
    if (!team || !channelId) return
    const first = takeInitialFeed?.(channelId)
    return createChannelFeed(access, team.id, channelId, lifetime.signal, first && 'messages' in first ? first : undefined)
  })
  const viewport = channelFeed && channelViewport(
    channelFeed, () => feed, () => channel?.last_read_seq, lifetime.signal, () => true,
  )
  const messages = $derived(channelFeed?.messages ?? [])
  const error = $derived(channelFeed?.error)
  const anchor = untrack(() => page.url.hash.startsWith('#message-') ? page.url.hash.slice(9) : undefined)

  onMount(() => {
    if (!channelFeed || !channelId || !viewport) return
    const stop = subscribe(channelId, viewport.refresh)
    void channelFeed.refresh(undefined, anchor)
    return () => {
      stop()
      lifetime.abort()
    }
  })
  let positioned = false
  $effect(() => {
    if (positioned || !channel || !snapshot || !channelFeed || channelFeed.loading || error || !viewport) return
    positioned = true
    void viewport.position(true, anchor)
  })
  async function dismissChecklist() {
    if (!team || busy) return
    busy = true
    try {
      await access.api.dismissOnboarding(team.id)
      dismissed = true
      await access.summary.refresh()
    } catch (cause) {
      showCoworkError(cause)
    } finally {
      busy = false
    }
  }
  function setMembers(open: boolean) {
    const url = new URL(page.url)
    url.searchParams.set('members', open ? '1' : '0')
    void goto(url, { replaceState: true, noScroll: true, keepFocus: true })
  }
</script>

<svelte:document onvisibilitychange={() => viewport?.markVisible()} />
<main class:hidden={narrow.current && (showMembers || showSettings)} class="flex min-w-0 flex-1 flex-col bg-surface">
  <header class="flex h-14 shrink-0 items-center gap-3 border-b bg-card px-5">
    {#if channel && snapshot}
      {#if channel.kind === 'dm'}{@render humanAvatar(
          peer,
          'size-6',
          snapshot.online_user_ids.includes(peer?.user_id ?? ''),
        )}{/if}
      <h1 class="min-w-0 truncate font-semibold">{title}</h1>
      <span class="flex-1 truncate text-sm text-muted-foreground">{channel.topic}</span>
      {#if channel.kind === 'channel' && team}
        {@const path = '/teams/' + team.slug + '/c/' + channel.id + '/t/'}
        <Popover.Root><Popover.Trigger class="text-sm font-medium">Topics</Popover.Trigger>
          <Popover.Content class="grid gap-2">
            {#each (snapshot.recent_topics ?? []).filter(t => t.parent_channel_id === channel.id) as topic (topic.id)}
              <a class="truncate hover:underline" href={path + topic.id}>{topic.name}</a>
            {/each}
            <Button variant="ghost" href={'/teams/' + team.slug + '/c/' + channel.id + '?topics=all'}>Browse topics</Button>
            <Button variant="outline" href={path + 'new'}>New topic</Button>
          </Popover.Content>
        </Popover.Root>
      {/if}
      <Button
        variant="ghost"
        size="sm"
        onclick={() => setMembers(!showMembers)}
        aria-label="Members"
        aria-expanded={showMembers}
      >
        <Avatar.Group>
          {#each snapshot.members.slice(0, 4) as person (person.user_id)}{@render humanAvatar(
              person,
              'size-6',
            )}{/each}
          <Avatar.GroupCount class="size-6">{snapshot.members.length}</Avatar.GroupCount>
        </Avatar.Group>
      </Button>
    {:else}<Skeleton class="h-4 w-28" /><Skeleton class="h-3 w-24" /><Skeleton class="ml-auto h-6 w-16 rounded-full" />{/if}
  </header>
  {#if team && channel?.is_default && snapshot && !team.onboarding_dismissed_at && !dismissed && !(hasBot && invited)}
    <Item.Root size="sm" class="rounded-none border-b bg-card px-5" aria-label="Team setup checklist">
      <strong class="inline-flex items-center gap-1">Create team <CheckIcon /></strong>
      {#if team.role === 'owner'}<Button
          variant="link"
          size="sm"
          onclick={() => (inviteOpen = true)}
        >
          Invite members {#if invited}<CheckIcon />{/if}
        </Button>{/if}
      <Button size="sm" variant="outline" onclick={() => (botsOpen = true)}>
        Add my bots {#if hasBot}<CheckIcon />{/if}
      </Button>
      <Button
        size="sm"
        variant="ghost"
        class="ml-auto"
        disabled={busy}
        onclick={dismissChecklist}
      >
        Dismiss checklist
      </Button>
    </Item.Root>
  {/if}
  {#if error && viewport && channel}{@render errorAlert(error, () => viewport.refresh())}{/if}
  <div class="min-h-0 flex-1 overflow-auto p-5" bind:this={feed} onscroll={() => viewport?.markVisible()}>
    <div class="mx-auto grid max-w-3xl gap-4">
      {#if !team || !channel || !snapshot || !channelFeed || !viewport || channelFeed.loading}
        {#if !loadingError}{@render messageSkeleton('Loading messages…', channel?.kind === 'dm' ? 'dm' : 'channel')}{/if}
      {:else}
      {#if channelFeed.hasOlder}<Button variant="ghost" onclick={viewport.older}>Load earlier messages</Button>{/if}
      {#if !messages.length && !error}{@render emptyState('No messages yet')}{/if}
      {#each messages as message (message.id)}
        <MessageRow {message} {team} {snapshot} {channelFeed} channelId={channel.id} chat={channel.kind === 'channel'} refresh={viewport.refresh} />
      {/each}
      {/if}
    </div>
  </div>
  <div class="px-4 pb-[max(0.5rem,env(safe-area-inset-bottom))] md:px-8 md:pb-[max(1.25rem,env(safe-area-inset-bottom))]">
    {#if channel && team && snapshot && viewport}
      <Composer
        channelId={channel.id}
        dmPeerId={channel.kind === 'dm' ? channel.peer_user_id : undefined}
        teamId={team.id}
        label={title}
        members={snapshot}
        onlineUserIds={snapshot.online_user_ids}
        refresh={viewport.refresh}
      />
    {:else if !loadingError}{@render composerSkeleton()}{/if}
  </div>
</main>
{#if showSettings && team && channel}
  <ChannelSettings
    {team}
    {channel}
    {onUpdated}
    onClose={() => setMembers(false)}
    onArchived={() => calibrate(true)}
  />
{:else if showSettings}
  <aside aria-label="Channel settings" aria-busy="true" class="flex w-full shrink-0 flex-col border-l bg-card md:w-[380px]">
    <div class="flex h-12 items-center border-b pl-5 text-sm font-semibold">Channel settings</div>
    <div class="grid gap-4 px-5 py-6"><Skeleton class="h-4 w-24" /><Skeleton class="h-8 w-full" /><Skeleton class="h-16 w-full" /></div>
  </aside>
{:else if showMembers}
    <div
      class="flex shrink-0 overflow-clip max-md:w-full max-md:flex-col max-md:[&>aside]:w-full max-md:[&>aside]:min-h-0 max-md:[&>aside]:flex-1"
      transition:slide={{ axis: 'x', duration: prefersReducedMotion.current ? 0 : 200, easing: linear }}
    >
      {#if narrow.current}<div class="border-b px-4 py-2"><Button variant="ghost" onclick={() => setMembers(false)}>Back to chat</Button></div>{/if}
      {#if team && channel && snapshot && presence}
        <MembersPanel
          {presence}
          preference={snapshot.my_presence_preference}
          {team}
          members={snapshot}
          onlineUserIds={snapshot.online_user_ids}
          {myId}
          openDm={async (id) => {
            await calibrate()
            await goto('/teams/' + team.slug + '/c/' + id)
          }}
          openInvite={() => (inviteOpen = true)}
          openBots={() => (botsOpen = true)}
        />
      {:else}
        <aside aria-label="Members" aria-busy="true" class="flex w-[300px] shrink-0 flex-col border-l bg-card">
          <div class="flex h-12 items-center border-b px-3 text-sm font-medium">Members</div>
          <div class="p-3"><Skeleton class="h-8 w-full" /></div>
          <div class="flex-1 px-3">
            {#each [0, 1, 2] as row (row)}<div class="flex min-h-11 items-center gap-2 px-1"><Skeleton class="size-7 rounded-full" /><Skeleton class="h-3 w-24" /></div>{/each}
          </div>
          <div class="grid gap-2 border-t p-3"><Skeleton class="h-8 w-full" />{#if team?.role === 'owner'}<Skeleton class="h-8 w-full" />{/if}</div>
        </aside>
      {/if}
    </div>
{/if}
{#if team && channel}
<InviteDialog {team} bind:open={inviteOpen} />
<MyBotsDialog {team} bind:open={botsOpen} onSaved={calibrate} />
{/if}
