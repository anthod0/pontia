<script lang="ts">
  import { showCoworkError } from './errorToast'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import DevTeamEntry from "./DevTeamEntry.svelte"
  import { teamSummary, teamAvatar, countBadge, errorAlert, messageSkeleton, topicsSkeleton, composerSkeleton } from './CoworkPresentation.svelte'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import TeamSettings from './TeamSettings.svelte'
  import GearIcon from 'phosphor-svelte/lib/GearIcon'
  import UserPlusIcon from 'phosphor-svelte/lib/UserPlusIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import * as RadioGroup from '$lib/components/ui/radio-group'
  import { Label } from '$lib/components/ui/label'
  import * as Empty from '$lib/components/ui/empty'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import { provideEnglish } from '$lib/i18n/context'
  import { untrack } from 'svelte'
  import { page } from '$app/state'
  import { goto } from '$app/navigation'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import CaretUpDownIcon from 'phosphor-svelte/lib/CaretUpDownIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import AppSidebar from '../../components/layout/AppSidebar.svelte'
  import { useDashboardHost } from '../../device/hostContext'
  import { createTeamSession, inviteCode } from './teamSession.svelte'
  import { useCowork } from './context'
  import { humanAvatar } from './MembersPanel.svelte'
  import type { ChannelSummary, TeamSnapshot } from './types'
  import FileDropZone from '../../components/chat/FileDropZone.svelte'
  import TopicView from './TopicView.svelte'
  import NewTopicView from './NewTopicView.svelte'
  import ForumView from './ForumView.svelte'
  import ChannelSettings from './ChannelSettings.svelte'
  import ChatsIcon from 'phosphor-svelte/lib/ChatsIcon'
  import { CoworkError } from './context'
  import Channel from './Channel.svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'

  const access = useCowork()
  const { api, summary } = access
  provideEnglish()

  let {
    slug,
    channelId,
    topicId,
    newTopic = false,
    settings = false,
  }: { slug?: string; channelId?: string; topicId?: string; newTopic?: boolean; settings?: boolean } = $props()
  const host = useDashboardHost()
  const teams = $derived(summary.teams)
  let dialog = $state<'' | 'team' | 'join' | 'channel'>('')
  let busy = $state(false)
  let channelKind = $state<'channel' | 'forum'>('channel')
  let name = $state('')
  const session = createTeamSession(access, (): string | undefined => channelId ?? listed?.last_channel_id ?? undefined, () => {
    toast.info('You no longer have access to this team.')
    void goto('/teams', { replaceState: true })
  })
  const snapshot: TeamSnapshot | undefined = $derived(session.snapshot)
  const channels: ChannelSummary[] = $derived(snapshot?.channels ?? [])
  const listed = $derived(teams.find((team) => team.slug === slug || team.id === slug))
  const teamId = $derived(listed?.id)
  const current = $derived(listed && { ...listed, ...snapshot?.team })
  const selected = $derived(
    settings
      ? undefined
      : channelId
        ? channels.find((c) => c.id === channelId)
        : (channels.find((c) => c.id === current?.last_channel_id) ?? channels.find((c) => c.is_default)),
  )
  const { calibrate } = session
  $effect(() => {
    if (!slug && !summary.refreshing && !summary.error && teams[0]) {
      void goto('/teams/' + teams[0].slug, { replaceState: true })
    }
  })
  $effect(() => {
    const id = teamId
    if (id) return untrack(() => session.connect(id, !settings && !topicId && !newTopic && page.url.searchParams.get('topics') !== 'all' && page.url.searchParams.get('status') !== 'closed'))
  })
  $effect(() => {
    if (slug && !settings && !channelId && selected) {
      void goto('/teams/' + slug + '/c/' + selected.id + page.url.search + page.url.hash, {replaceState:true})
      return
    }
    if (!channelId || !snapshot || !teamId || selected) return
    const controller = new AbortController()
    const base = '/teams/' + slug
    const hash = page.url.hash
    void api.topic(teamId, channelId, controller.signal).then(({topic}) => {
      if (!controller.signal.aborted) return goto(base + '/c/' + topic.parent_channel_id + '/t/' + topic.id + hash, { replaceState: true })
    }).catch(cause => {
      if (controller.signal.aborted) return
      if (cause instanceof CoworkError && [403,404,410].includes(cause.status)) void goto(base, {replaceState: true})
      else showCoworkError(cause)
    })
    return () => controller.abort()
  })
  function openDialog(mode: typeof dialog) {
    channelKind = 'channel'
    name = ''
    dialog = mode
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!name.trim() || busy) return
    busy = true
    try {
      const value = name.trim()
      if (dialog === 'join') {
        await goto('/teams/join/' + inviteCode(value))
      } else if (dialog === 'team') {
        const team = await api.createTeam(value)
        await summary.refresh()
        await goto('/teams/' + team.slug)
      } else if (current) {
        const channel = await api.createChannel(current.id, value, channelKind)
        await calibrate()
        await goto('/teams/' + current.slug + '/c/' + channel.id)
      }
      dialog = ''
    } catch (e) {
      showCoworkError(e)
    } finally {
      busy = false
    }
  }
</script>

<Sidebar.Provider class="h-svh overflow-hidden">
  <AppSidebar
    settingsScope={host.routeScope ?? ''}
    showBackToChat
    showDeviceNavigation={false}
    onNewChat={host.openNewChat}
    onSettings={host.openSettings}
    settingsDisabled={!host.routeScope}
  >
    {#snippet deviceSwitcher()}
      <Sidebar.Group>
        <Sidebar.Menu>
          <Sidebar.MenuItem>
            <DropdownMenu.Root>
              <Sidebar.MenuButton size="lg" isActive={settings}>
                {#snippet child({ props })}<DropdownMenu.Trigger {...props}>
                    {@render teamAvatar(current?.name ?? 'T', current?.avatar_url)}
                    <span class="flex-1">
                      <strong class="block text-sm">{current?.name ?? 'My teams'}</strong>{#if current}<small>
                          {current.member_count}
                          {current.member_count === 1 ? 'member' : 'members'}
                        </small>{/if}
                    </span><CaretUpDownIcon />
                  </DropdownMenu.Trigger>{/snippet}
              </Sidebar.MenuButton>
              <DropdownMenu.Content class="min-w-64" align="start">
                {#if current}
                  {@render teamSummary(current)}
                  <DropdownMenu.Separator />
                  <DropdownMenu.Item onSelect={() => goto('/teams/' + current!.slug + '/settings')}>
                    <GearIcon />{current.role === 'owner' ? 'Team settings' : 'Team info'}
                  </DropdownMenu.Item>
                  {#if current.role === 'owner'}
                    <DropdownMenu.Item onSelect={() => goto('/teams/' + current!.slug + '/settings#invites')}>
                      <UserPlusIcon />Invite members…
                    </DropdownMenu.Item>
                  {/if}
                  <DropdownMenu.Separator />
                {/if}
                <DropdownMenu.Label>My teams</DropdownMenu.Label>
                <DropdownMenu.RadioGroup
                  value={current?.slug}
                  onValueChange={(value) => goto('/teams/' + value)}
                >
                  {#each teams as team (team.id)}<DropdownMenu.RadioItem value={team.slug}>
                      {@render teamAvatar(
                        team.name,
                        team.avatar_url,
                      )}{team.name}{#if team.pending_inbox_count}{@render countBadge(
                          team.pending_inbox_count,
                          true,
                        )}{:else if team.unread_attention_count}<span
                          role="img"
                          aria-label="Unread notifications"
                          class="ml-auto size-[7px] rounded-chip bg-primary"
                        ></span>{/if}
                    </DropdownMenu.RadioItem>{/each}
                </DropdownMenu.RadioGroup>
                <DropdownMenu.Separator /><DropdownMenu.Item onSelect={() => openDialog('team')}>
                  Create team
                </DropdownMenu.Item>
                <DropdownMenu.Item onSelect={() => openDialog('join')}>Join team…</DropdownMenu.Item>
              </DropdownMenu.Content>
            </DropdownMenu.Root>
          </Sidebar.MenuItem>
        </Sidebar.Menu>
      </Sidebar.Group>
    {/snippet}
    {#snippet groups()}
      {#if current && snapshot}
        {#each ['channel', 'dm'] as kind (kind)}
          <Sidebar.Group>
            <div class="flex items-center justify-between">
              <Sidebar.GroupLabel>{kind === 'dm' ? 'Direct messages' : 'Channels'}</Sidebar.GroupLabel>
              {#if kind === 'channel'}
                <Tooltip.Root>
                  <Tooltip.Trigger>
                    {#snippet child({ props })}<Sidebar.GroupAction
                        {...props}
                        aria-label="Create channel"
                        onclick={() => openDialog('channel')}
                      >
                        <PlusIcon />
                      </Sidebar.GroupAction>{/snippet}
                  </Tooltip.Trigger><Tooltip.Content>Create channel</Tooltip.Content>
                </Tooltip.Root>
              {/if}
            </div>
            <Sidebar.Menu>
              {#each channels.filter((c) => c.kind === kind || (kind === 'channel' && c.kind === 'forum')) as c (c.id)}
                {@const recent = (snapshot.recent_topics ?? []).filter(t => t.parent_channel_id === c.id).slice(0,5)}
                {@const editable = current.role === 'owner' && c.kind !== 'dm'}
                {@const active = c.id === selected?.id}
                {@const panelOpen = active && page.url.searchParams.get('members') === 'settings'}
                {@const peer = snapshot?.members.find((m) => m.user_id === c.peer_user_id)}
                {@const count = kind === 'dm' ? c.unread_count : c.unread_mention_count}
                <Sidebar.MenuItem>
                  <Sidebar.MenuButton class={count || editable ? 'pr-9' : ''} isActive={active}>
                    {#snippet child({ props })}
                      <a {...props} href={'/teams/' + current.slug + '/c/' + c.id}>
                        {#if kind === 'dm'}
                          {@render humanAvatar(
                            peer,
                            'size-5',
                            snapshot?.online_user_ids.includes(c.peer_user_id ?? ''),
                          )}
                        {:else if c.kind === 'forum'}<ChatsIcon />{/if}
                        <span class:font-semibold={c.unread_count > 0}>
                          {kind === 'dm' ? (peer?.display_name ?? c.peer_user_id ?? 'Member') : c.kind === 'forum' ? c.name : '# ' + c.name}
                        </span>
                      </a>
                    {/snippet}
                  </Sidebar.MenuButton>
                  {#if editable}
                    <Tooltip.Root>
                      <Tooltip.Trigger>
                        {#snippet child({ props })}
                          <Sidebar.MenuAction
                            {...props}
                            showOnHover={!active}
                            class="bg-transparent text-muted-foreground hover:bg-transparent hover:text-heading aria-pressed:text-primary"
                            aria-label={'Channel settings for ' + (c.kind === 'forum' ? '' : '#') + c.name}
                            aria-pressed={panelOpen}
                            onclick={() =>
                              goto(
                                '/teams/' +
                                  current!.slug +
                                  '/c/' +
                                  c.id +
                                  '?members=' +
                                  (panelOpen ? '0' : 'settings'),
                              )}
                          >
                            <GearIcon />
                          </Sidebar.MenuAction>
                        {/snippet}
                      </Tooltip.Trigger>
                      <Tooltip.Content side="right">Channel settings</Tooltip.Content>
                    </Tooltip.Root>
                  {/if}
                  {#if count && !(editable && active)}<Sidebar.MenuBadge
                      class={[
                        'h-4 min-w-4 rounded-chip bg-primary-solid px-1 text-10 text-white',
                        editable &&
                          'group-hover/menu-item:hidden group-has-[:focus-visible]/menu-item:hidden touch-target:hidden',
                      ]}
                    >
                      {count > 99 ? '99+' : count}
                    </Sidebar.MenuBadge>{/if}
                  {#if c.kind === 'channel' && recent.length}
                    <Sidebar.MenuSub>
                      {#each recent as topic (topic.id)}
                        <Sidebar.MenuSubItem><Sidebar.MenuSubButton href={'/teams/' + current.slug + '/c/' + c.id + '/t/' + topic.id} isActive={topicId === topic.id}><span>{topic.name}</span></Sidebar.MenuSubButton></Sidebar.MenuSubItem>
                      {/each}
                    </Sidebar.MenuSub>
                  {/if}
                </Sidebar.MenuItem>
              {/each}
            </Sidebar.Menu>
          </Sidebar.Group>
        {/each}
      {:else if !summary.error && !session.error && (!summary.ready || current)}
        {#each ['Channels', 'Direct messages'] as label (label)}
          <Sidebar.Group><Sidebar.GroupLabel>{label}</Sidebar.GroupLabel>
            <Sidebar.Menu><Sidebar.MenuItem><div class="flex h-8 items-center gap-2 px-2">
              {#if label === 'Direct messages'}<Skeleton class="size-5 rounded-full" />{/if}<Skeleton class="h-3 w-20" />
            </div></Sidebar.MenuItem></Sidebar.Menu>
          </Sidebar.Group>
        {/each}
      {/if}
    {/snippet}
  </AppSidebar>
  {#if current && settings && session.snapshot && !session.error}
    <TeamSettings bind:data={session.snapshot} refresh={() => calibrate(true)} onExit={() => void goto('/teams')} />
  {:else if settings && (current || (!summary.ready && !summary.error))}
    <main class="flex min-w-0 flex-1 flex-col bg-surface">
      {#if session.error}{@render errorAlert(session.error, () => calibrate(true), 'Reload')}
      {:else}
        <header class="flex h-14 shrink-0 items-center gap-2 border-b bg-card px-5"><Skeleton class="size-6" /><Skeleton class="h-4 w-32" /></header>
        <div class="px-6 lg:px-10"><div role="status" aria-label="Loading team settings…" class="mx-auto grid max-w-[720px] gap-8 pt-5">
          {#if current?.role === 'member'}
            <div class="mt-4 flex items-center gap-4"><Skeleton class="size-16 rounded-panel" /><Skeleton class="h-5 w-32" /></div>
          {:else}
            <div class="flex h-10 items-center gap-6 border-b">{#each [0,1,2,3] as tab (tab)}<Skeleton class="h-4 w-12" />{/each}</div>
            <div class="grid grid-cols-[auto_minmax(0,1fr)] gap-6 max-sm:grid-cols-1">
              <Skeleton class="size-20 rounded-panel max-sm:justify-self-center" />
              <div class="grid gap-2"><Skeleton class="h-4 w-12" /><Skeleton class="h-8 w-full" /><Skeleton class="mt-2 h-4 w-20" /><Skeleton class="h-16 w-full" /></div>
            </div>
          {/if}
        </div></div>
      {/if}
    </main>
  {:else if current || (!summary.error && (!summary.ready || (!slug && teams.length)))}
    <div class="flex min-w-0 flex-1 flex-col">
      {#if session.error}{@render errorAlert(session.error, () => calibrate(true))}{/if}
      <div class="flex min-h-0 flex-1">
        {#key current?.id + '/' + selected?.id + '/' + (topicId ?? newTopic)}
          <FileDropZone>
            {#if current && snapshot && selected && newTopic && (selected.kind === 'forum' || selected.kind === 'channel')}
              <NewTopicView team={current} channel={selected} {snapshot} />
            {:else if current && snapshot && selected && topicId}
              <TopicView team={current} channel={selected} {snapshot} {topicId} subscribe={session.subscribe}/>
            {:else if current && selected && (selected.kind === 'forum' || (selected.kind === 'channel' && page.url.searchParams.get('topics') === 'all'))}
              <ForumView takeInitialFeed={session.takeInitialFeed} team={current} channel={selected} subscribe={session.subscribe} />
              {#if current.role === 'owner' && page.url.searchParams.get('members') === 'settings'}
                <ChannelSettings team={current} channel={selected} onUpdated={session.updateChannel} onArchived={() => calibrate(true)} onClose={() => goto(page.url.pathname)} />
              {/if}
            {:else if !topicId && !newTopic && (selected || page.url.searchParams.get('topics') !== 'all')}
              <Channel
                team={current}
                channel={selected}
                {snapshot}
                presence={session.presence}
                takeInitialFeed={session.takeInitialFeed}
                subscribe={session.subscribe}
                {calibrate}
                onUpdated={session.updateChannel}
                loadingError={!!session.error}
              />
            {:else if !session.error}
              <main class="flex min-w-0 flex-1 flex-col bg-surface" aria-busy="true">
                <header class="flex h-14 shrink-0 items-center border-b bg-card px-5"><Skeleton class="h-4 w-36" /></header>
                {#if newTopic}
                  <div class="mx-auto grid w-full max-w-3xl gap-4 p-5">
                    <div class="grid gap-2"><Skeleton class="h-4 w-20" /><Skeleton class="h-8 w-full" /></div>
                    {#if page.url.searchParams.has('from')}<Skeleton class="h-8 w-full" />{:else}{@render composerSkeleton(isMobileShell())}{/if}
                  </div>
                {:else}<div class="min-h-0 flex-1 overflow-auto p-5"><div class="mx-auto max-w-3xl">
                  {#if topicId}<section class="rounded-panel border bg-card p-4">{@render messageSkeleton('Loading topic…', 'opening')}</section>
                  {:else}{@render topicsSkeleton()}{/if}
                </div></div>{/if}
                {#if topicId}<div class="px-8 pb-5">{@render composerSkeleton()}</div>{/if}
              </main>
            {/if}
          </FileDropZone>
        {/key}
      </div>
    </div>
  {:else}
    <main class="grid flex-1 place-content-center justify-items-center gap-3 bg-surface">
      {#if summary.error}{@render errorAlert(String(summary.error), () => summary.refresh(), 'Reload')}
      {:else if slug}<h1>Team not found</h1>
        <Button variant="link" href="/teams">My teams</Button>
      {:else}<Empty.Root>
          <Empty.Header>
            <Empty.Title role="heading" aria-level={1}>You haven’t joined a team yet</Empty.Title>
            <Empty.Description>Join a team with an invite link or create your own.</Empty.Description>
          </Empty.Header><Empty.Content>
            <Button onclick={() => openDialog('team')}>Create team</Button><Button
              variant="outline"
              onclick={() => openDialog('join')}
            >
              Join team…
            </Button>
          </Empty.Content>
          <DevTeamEntry />
        </Empty.Root>{/if}
    </main>
  {/if}
</Sidebar.Provider>
<Dialog.Root
  open={!!dialog}
  onOpenChange={(v) => {
    if (!v) dialog = ''
  }}
>
  <ResponsiveDialog mode="sheet" dismiss={() => (dialog = '')}>
    <Dialog.Header class="max-sm:mb-4">
      <Dialog.Title>
        {dialog === 'team' ? 'Create team' : dialog === 'channel' ? 'Create channel' : 'Join team'}
      </Dialog.Title><Dialog.Description class="sr-only">
        {dialog === 'join' ? 'Invite link or code' : dialog === 'team' ? 'Team name' : 'Channel name'}
      </Dialog.Description>
    </Dialog.Header>
    <form class="grid gap-4" onsubmit={submit}>
      <div class="grid gap-2">
        <Label for="team-field">
          {dialog === 'team' ? 'Team name' : dialog === 'channel' ? 'Channel name' : 'Invite link or code'}
        </Label><Input
          id="team-field"
          required
          maxlength={dialog === 'join' ? undefined : 100}
          bind:value={name}
        />
      </div>
      {#if dialog === 'channel'}
        <fieldset class="grid gap-2">
          <legend class="mb-2 text-sm font-medium">Channel type</legend>
          <RadioGroup.Root aria-label="Channel type" bind:value={channelKind} class="flex gap-4">
            {#each ['channel', 'forum'] as value (value)}
              <div class="flex items-center gap-2">
                <RadioGroup.Item id={'kind-' + value} {value} />
                <Label for={'kind-' + value}>{value === 'channel' ? 'Chat' : 'Forum'}</Label>
              </div>
            {/each}
          </RadioGroup.Root>
        </fieldset>
      {/if}
      <Dialog.Footer>
        <Button variant="outline" disabled={busy} onclick={() => (dialog = '')}>Cancel</Button><Button
          type="submit"
          disabled={busy || !name.trim()}
        >
          {dialog === 'join' ? 'View invite' : 'Create'}
        </Button>
      </Dialog.Footer>
    </form>
  </ResponsiveDialog>
</Dialog.Root>
