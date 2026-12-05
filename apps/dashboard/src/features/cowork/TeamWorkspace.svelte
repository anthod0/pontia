<script lang="ts">
  import { teamSummary, teamAvatar, countBadge, errorAlert, loadingState } from './CoworkPresentation.svelte'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import TeamSettings from './TeamSettings.svelte'
  import GearIcon from 'phosphor-svelte/lib/GearIcon'
  import UserPlusIcon from 'phosphor-svelte/lib/UserPlusIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import { Label } from '$lib/components/ui/label'
  import * as Empty from '$lib/components/ui/empty'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import { provideEnglish } from '$lib/i18n/context'
  import { onMount, untrack } from 'svelte'
  import { page } from '$app/state'
  import { goto } from '$app/navigation'
  import { teamPresence } from './presence.svelte'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import CaretUpDownIcon from 'phosphor-svelte/lib/CaretUpDownIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import AppSidebar from '../../components/layout/AppSidebar.svelte'
  import { useDashboardHost } from '../../device/hostContext'
  import { CoworkError, useCowork } from './context'
  import { humanAvatar } from './MembersPanel.svelte'
  import type { Team, ChannelSummary, TeamSnapshot } from './types'
  import FileDropZone from '../../components/chat/FileDropZone.svelte'
  import Channel from './Channel.svelte'

  const access = useCowork()
  const { cowork, summary } = access
  provideEnglish()

  let {
    slug,
    channelId,
    settings = false,
  }: { slug?: string; channelId?: string; settings?: boolean } = $props()
  const host = useDashboardHost()
  let teams = $state<Team[]>([])
  let ready = $state(false)
  let error = $state('')
  let dialog = $state<'' | 'team' | 'join' | 'channel'>('')
  let busy = $state(false)
  let name = $state('')
  let channels = $state<ChannelSummary[]>([])
  let snapshot = $state.raw<TeamSnapshot>()
  let revision = $state(0)
  const listed = $derived(teams.find((team) => team.slug === slug || team.id === slug))
  const current = $derived(listed && { ...listed, ...snapshot?.team })
  const selected = $derived(
    settings
      ? undefined
      : channelId
        ? channels.find((c) => c.id === channelId)
        : (channels.find((c) => c.id === current?.last_channel_id) ?? channels.find((c) => c.is_default)),
  )
  const selectedId = $derived(selected?.id)
  const lifetime = new AbortController()
  const presence = teamPresence(access.cowork, (fields) => {
    if (snapshot) snapshot = { ...snapshot, ...fields }
  }, lifetime.signal)
  let generation = 0
  async function load() {
    try {
      teams = (await cowork<{ teams: Team[] }>('/teams', undefined, { signal: lifetime.signal })).teams
      if (!slug && teams.length) await goto('/teams/' + teams[0].slug, { replaceState: true })
      error = ''
    } catch (e) {
      if (!lifetime.signal.aborted) error = String(e)
    }
    ready = true
  }
  onMount(() => {
    void load()
    void summary.refresh()
    return () => lifetime.abort()
  })
  async function calibrate(unscoped = false) {
    if (!listed) return
    presence.beginLoad()
    const request = ++generation
    const cid = unscoped ? undefined : selected?.id
    try {
      const data = await cowork<TeamSnapshot>(
        '/teams/' + listed.id + '/snapshot' + (cid ? '?channel_id=' + cid : ''),
        undefined,
        { signal: lifetime.signal },
      )
      if (request !== generation || lifetime.signal.aborted) return
      error = ''
      snapshot = presence.finishLoad(data)
      channels = data.channels
      if (channelId && !channels.some((c) => c.id === channelId)) {
        await goto('/teams/' + slug, { replaceState: true })
      }
    } catch (e) {
      if (request !== generation || lifetime.signal.aborted) return
      if (cid && e instanceof CoworkError && e.message === 'channel_archived') await calibrate(true)
      else error = String(e)
    }
  }
  $effect(() => {
    const id = listed?.id
    if (!id) return
    const controller = new AbortController()
    async function connect() {
      try {
        const list = (
          await cowork<{ channels: ChannelSummary[] }>('/teams/' + id + '/channels', undefined, {
            signal: controller.signal,
          })
        ).channels
        if (!snapshot && !controller.signal.aborted) channels = list
      } catch (e) {
        if (!controller.signal.aborted) error = String(e)
      }
    }
    void connect()
    let flush: ReturnType<typeof setTimeout> | undefined
    let feedChanged = false
    let summaryChanged = false
    const ws = access.connectTeamWs(id, {
      onOpen() {
        void calibrate()
        revision++
        void summary.refresh()
      },
      onEvent(event) {
        if (presence.receive(event)) return
        feedChanged ||=
          (event.type.startsWith('message.') ||
            event.type === 'request.updated' ||
            event.type === 'inbox.updated') &&
          (!event.channel_id || event.channel_id === selectedId)
        summaryChanged ||=
          event.type === 'attention.updated' ||
          event.type === 'inbox.updated' ||
          event.type === 'request.updated' ||
          event.type.startsWith('member.') ||
          event.type === 'team.updated' ||
          event.type === 'owner.transferred'
        // A single write can broadcast message, request, inbox and attention events.
        flush ??= setTimeout(() => {
          flush = undefined
          void calibrate()
          if (feedChanged) revision++
          if (summaryChanged) void summary.refresh()
          feedChanged = false
          summaryChanged = false
        }, 50)
      },
      onMembershipRevoked() {
        clearTimeout(flush)
        lifetime.abort()
        snapshot = undefined
        toast.info('You no longer have access to this team.')
        void summary.refresh()
        void goto('/teams', { replaceState: true })
      },
    })
    return () => {
      clearTimeout(flush)
      controller.abort()
      ws.close()
    }
  })
  $effect(() => {
    if ((settings && listed) || selectedId || (channelId && channels.length))
      untrack(() => {
        void calibrate()
      })
  })
  function openDialog(mode: typeof dialog) {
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
        const match = value.match(
          /^(?:https?:\/\/[^/?#]+\/teams\/join\/|\/teams\/join\/)?([A-Za-z0-9_-]+)\/?(?:[?#].*)?$/,
        )
        if (!match) throw new Error('Enter a valid invite code or link.')
        await goto('/teams/join/' + match[1])
      } else if (dialog === 'team') {
        const team = await cowork<Pick<Team, 'slug'>>('/teams', { name: value })
        await goto('/teams/' + team.slug)
      } else if (current) {
        const channel = await cowork<ChannelSummary>('/teams/' + current.id + '/channels', { name: value })
        await calibrate()
        await goto('/teams/' + current.slug + '/c/' + channel.id)
      }
      dialog = ''
    } catch (e) {
      toast.error(String(e))
    } finally {
      busy = false
    }
  }
</script>

<Sidebar.Provider class="h-svh overflow-hidden">
  <AppSidebar
    showBackToChat
    showSchedule={false}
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
                      {@const counts = summary.teams.find((t) => t.id === team.id) ?? team}
                      {@render teamAvatar(
                        team.name,
                        team.avatar_url,
                      )}{team.name}{#if counts.pending_inbox_count}{@render countBadge(
                          counts.pending_inbox_count,
                          true,
                        )}{:else if counts.unread_attention_count}<span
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
      {#if current && !snapshot}<Sidebar.MenuSkeleton />{:else if current}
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
              {#each channels.filter((c) => c.kind === kind) as c (c.id)}
                {@const editable = current.role === 'owner' && c.kind === 'channel'}
                {@const active = c.id === selectedId}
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
                        {/if}
                        <span class:font-semibold={c.unread_count > 0}>
                          {kind === 'dm' ? (peer?.display_name ?? c.peer_user_id ?? 'Member') : '# ' + c.name}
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
                            aria-label={'Channel settings for #' + c.name}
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
                </Sidebar.MenuItem>
              {/each}
            </Sidebar.Menu>
          </Sidebar.Group>
        {/each}
      {/if}
    {/snippet}
  </AppSidebar>
  {#if current && settings && snapshot && !error}
    <TeamSettings bind:data={snapshot} refresh={() => calibrate(true)} onExit={() => void goto('/teams')} />
  {:else if current && selected && snapshot}
    <div class="flex min-w-0 flex-1 flex-col">
      {#if error}{@render errorAlert(error, () => calibrate(true))}{/if}
      <div class="flex min-h-0 flex-1">
        {#key current.id + selected.id}
          <FileDropZone>
            <Channel
              team={current}
              channel={selected}
              {snapshot}
              {presence}
              {revision}
              {calibrate}
              onUpdated={(updated) => (channels = channels.map((c) => (c.id === updated.id ? updated : c)))}
            />
          </FileDropZone>
        {/key}
      </div>
    </div>
  {:else if current}
    <main class="m-auto">
      {#if error}{@render errorAlert(error, () => calibrate(), 'Reload')}{:else}{@render loadingState(
          settings ? 'Loading team settings…' : 'Loading channel…',
        )}{/if}
    </main>
  {:else}
    <main class="grid flex-1 place-content-center justify-items-center gap-3 bg-surface">
      {#if error}{@render errorAlert(error, load, 'Reload')}
      {:else if !ready}{@render loadingState('Loading teams…')}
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
