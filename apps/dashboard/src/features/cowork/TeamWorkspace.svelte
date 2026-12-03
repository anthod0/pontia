<script lang="ts">
  import { provideEnglish } from '$lib/i18n/context'
  import { onMount, untrack } from 'svelte'
  import { goto } from '$app/navigation'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import CaretUpDownIcon from 'phosphor-svelte/lib/CaretUpDownIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { returnToLastPage } from '$lib/lastPage'
  import AppSidebar from '../../components/layout/AppSidebar.svelte'
  import { useDashboardHost } from '../../device/hostContext'
  import { CoworkError, useCowork } from './context'
  import { humanAvatar } from './MembersPanel.svelte'
  import type { Team, ChannelSummary, TeamSnapshot } from './types'
  import Channel from './Channel.svelte'

  const access = useCowork()
  const { cowork, summary } = access
  provideEnglish()

  let { slug, channelId }: { slug?: string; channelId?: string } = $props()
  const host = useDashboardHost()
  let teams = $state<Team[]>([])
  let ready = $state(false)
  let error = $state('')
  let dialog = $state<'' | 'team' | 'join' | 'channel' | 'dm'>('')
  let busy = $state(false)
  let name = $state('')
  let channels = $state<ChannelSummary[]>([])
  let snapshot = $state.raw<TeamSnapshot>()
  let revision = $state(0)
  const listed = $derived(teams.find((team) => team.slug === slug || team.id === slug))
  const current = $derived(listed && { ...listed, ...snapshot?.team })
  const selected = $derived(
    channelId
      ? channels.find((c) => c.id === channelId)
      : channels.find((c) => c.id === current?.last_channel_id) ?? channels.find((c) => c.is_default),
  )
  const selectedId = $derived(selected?.id)
  const lifetime = new AbortController()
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
      snapshot = data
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
    if (selectedId || (channelId && channels.length))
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
        const dm = dialog === 'dm'
        const channel = await cowork<ChannelSummary>(
          '/teams/' + current.id + (dm ? '/dms' : '/channels'),
          dm ? { peer_user_id: value } : { name: value },
        )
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
  <AppSidebar showSchedule={false} onSettings={host.openSettings} settingsDisabled={!host.routeScope}>
    {#snippet deviceSwitcher()}
      <div class="grid gap-2 px-3 py-4">
        <a href={host.routeScope || '/'} onclick={returnToLastPage} class="text-sm text-muted-foreground">
          ← Back to chat
        </a>
        <DropdownMenu.Root>
          <DropdownMenu.Trigger
            class="flex h-12 items-center gap-2 rounded-field px-2 text-left hover:bg-muted"
          >
            <span class="grid size-8 place-content-center rounded-field bg-primary/10 text-primary">
              {#if current?.avatar_url}<img
                  src={current.avatar_url}
                  alt=""
                  class="size-8 rounded-field object-cover"
                />
              {:else}{current?.name.slice(0, 2) ?? 'T'}{/if}
            </span>
            <span class="flex-1">
              <strong class="block text-sm">{current?.name ?? 'My teams'}</strong>{#if current}<small>
                  {current.member_count} {current.member_count === 1 ? 'member' : 'members'}
                </small>{/if}
            </span><CaretUpDownIcon />
          </DropdownMenu.Trigger>
          <DropdownMenu.Content class="min-w-52" align="start">
            <DropdownMenu.Label>My teams</DropdownMenu.Label>
            <DropdownMenu.RadioGroup
              value={current?.slug}
              onValueChange={(value) => goto('/teams/' + value)}
            >
              {#each teams as team (team.id)}<DropdownMenu.RadioItem value={team.slug}>
                  {@const counts = summary.teams.find((t) => t.id === team.id) ?? team}
                  {team.name}{#if counts.pending_inbox_count}<small
                      class="ml-auto rounded-chip bg-warning/10 px-2 text-warning"
                    >
                      {counts.pending_inbox_count}
                    </small>{:else if counts.unread_attention_count}<span
                      role="img"
                      aria-label="Unread notifications"
                      class="ml-auto size-2 rounded-chip bg-blue-500"
                    ></span>{/if}
                </DropdownMenu.RadioItem>{/each}
            </DropdownMenu.RadioGroup>
            <DropdownMenu.Separator /><DropdownMenu.Item onSelect={() => openDialog('team')}>
              Create team
            </DropdownMenu.Item>
            <DropdownMenu.Item onSelect={() => openDialog('join')}>Join team…</DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu.Root>
      </div>
    {/snippet}
    {#snippet groups()}
      {#if current}
        {#each ['channel', 'dm'] as kind (kind)}
          <Sidebar.Group>
            <div class="flex items-center justify-between">
              <Sidebar.GroupLabel>{kind === 'dm' ? 'Direct messages' : 'Channels'}</Sidebar.GroupLabel>
              <Button
                variant="ghost"
                size="sm"
                aria-label={kind === 'dm' ? 'Start a direct message' : 'Create channel'}
                onclick={() => openDialog(kind === 'dm' ? 'dm' : 'channel')}
              >
                +
              </Button>
            </div>
            {#each channels.filter((c) => c.kind === kind) as c (c.id)}
              {@const peer = snapshot?.members.find((m) => m.user_id === c.peer_user_id)}
              {@const count = kind === 'dm' ? c.unread_count : c.unread_mention_count}
              <Sidebar.MenuButton isActive={c.id === selected?.id}>
                {#snippet child({ props })}
                  <a {...props} href={'/teams/' + current.slug + '/c/' + c.id}>
                    {#if kind === 'dm'}
                      {@render humanAvatar(peer, 'size-5')}
                      <span
                        class={[
                          'size-1.5 rounded-chip',
                          snapshot?.online_user_ids.includes(c.peer_user_id ?? '')
                            ? 'bg-success'
                            : 'bg-muted-foreground',
                        ]}
                      ></span>
                    {/if}
                    <span class:font-semibold={c.unread_count > 0}>
                      {kind === 'dm' ? (peer?.display_name ?? c.peer_user_id ?? 'Member') : '# ' + c.slug}
                    </span>
                    {#if count}<small class="ml-auto rounded-chip bg-primary/10 px-2 text-primary">
                        {count}
                      </small>{/if}
                  </a>
                {/snippet}
              </Sidebar.MenuButton>
            {/each}
          </Sidebar.Group>
        {/each}
      {/if}
    {/snippet}
    {#snippet teamEntry()}{#if current}<Sidebar.MenuItem>
          <Sidebar.MenuButton>
            {#snippet child({ props })}<a {...props} href={'/teams/' + current.slug + '/settings'}>
                Team settings
              </a>{/snippet}
          </Sidebar.MenuButton>
        </Sidebar.MenuItem>{/if}{/snippet}
  </AppSidebar>
  {#if current && selected && snapshot}
    {#if error}<div role="alert" class="absolute top-14 z-10 rounded-field bg-card p-2 text-destructive">
        {error}<Button size="sm" onclick={() => calibrate(true)}>Retry</Button>
      </div>{/if}
    {#key current.id + selected.id}<Channel
        team={current}
        channel={selected}
        {snapshot}
        {revision}
        {calibrate}
      />{/key}
  {:else if current}
    <main class="m-auto">
      {#if error}<p role="alert">{error}</p>
        <Button onclick={() => calibrate()}>Reload</Button>{:else}Loading channel…{/if}
    </main>
  {:else}
    <main class="grid flex-1 place-content-center justify-items-center gap-3 bg-surface">
      {#if error}<p role="alert">{error}</p>
        <Button onclick={load}>Reload</Button>
      {:else if !ready}<p role="status">Loading teams…</p>
      {:else if slug}<h1>Team not found</h1>
        <a href="/teams">My teams</a>
      {:else}<h1 class="text-xl font-semibold">You haven’t joined a team yet</h1>
        <p>Join a team with an invite link or create your own.</p>
        <Button onclick={() => openDialog('team')}>Create team</Button><Button
          variant="outline"
          onclick={() => openDialog('join')}
        >
          Join team…
        </Button>{/if}
    </main>
  {/if}
</Sidebar.Provider>
<Dialog.Root
  open={!!dialog}
  onOpenChange={(v) => {
    if (!v) dialog = ''
  }}
>
  <Dialog.Content>
    <Dialog.Header>
      <Dialog.Title>
        {dialog === 'team'
          ? 'Create team'
          : dialog === 'channel'
            ? 'Create channel'
            : dialog === 'dm'
              ? 'Start a direct message'
              : 'Join team'}
      </Dialog.Title>
    </Dialog.Header>
    <form class="grid gap-4" onsubmit={submit}>
      {#if dialog === 'dm'}
        <label>
          Select a member<select required bind:value={name} class="block w-full rounded-field border p-2">
            <option value="">
              Choose a member
            </option>{#each snapshot?.members.filter((m) => m.user_id !== access.userId) ?? [] as m (m.user_id)}<option
                value={m.user_id}
              >
                {m.display_name ?? m.user_id}
              </option>{/each}
          </select>
        </label>
      {:else}
        <label>
          {dialog === 'team' ? 'Team name' : dialog === 'channel' ? 'Channel name' : 'Invite link or code'}<Input
            required
            maxlength={dialog === 'join' ? undefined : 100}
            bind:value={name}
          />
        </label>
      {/if}
      <Button type="submit" disabled={busy || !name.trim()}>
        {dialog === 'join' ? 'View invite' : dialog === 'dm' ? 'Open direct message' : 'Create'}
      </Button>
    </form>
  </Dialog.Content>
</Dialog.Root>
