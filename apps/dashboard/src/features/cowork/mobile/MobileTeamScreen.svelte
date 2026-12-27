<script lang="ts">
  import { showCoworkError } from '../errorToast'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import DevTeamEntry from "../DevTeamEntry.svelte"
  import { humanAvatar } from '../MembersPanel.svelte'
  import ChannelSettings from '../ChannelSettings.svelte'
  import TeamSettings from '../TeamSettings.svelte'
  import InviteDialog from '../InviteDialog.svelte'
  import UserPlusIcon from 'phosphor-svelte/lib/UserPlusIcon'
  import SignInIcon from 'phosphor-svelte/lib/SignInIcon'
  import { teamSummary, teamAvatar, errorAlert, countBadge } from '../CoworkPresentation.svelte'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import RobotIcon from 'phosphor-svelte/lib/RobotIcon'
  import GearIcon from 'phosphor-svelte/lib/GearIcon'
  import ChatsCircleIcon from 'phosphor-svelte/lib/ChatsCircleIcon'
  import ChatCircleIcon from 'phosphor-svelte/lib/ChatCircleIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import { Label } from '$lib/components/ui/label'
  import { Input } from '$lib/components/ui/input'
  import { Button } from '$lib/components/ui/button'
  import { provideEnglish } from '$lib/i18n/context'
  import { untrack } from 'svelte'
  import { goto } from '$app/navigation'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { useCowork } from '../context'
  import { createTeamSession, inviteCode } from '../teamSession.svelte'
  import MobileTeamMessagesScreen from './MobileTeamMessagesScreen.svelte'
  import MobileChannelScreen from './MobileChannelScreen.svelte'
  import MobileLayer from './MobileLayer.svelte'
  import MobileForumScreen from './MobileForumScreen.svelte'
  import MobileTopicScreen from './MobileTopicScreen.svelte'
  import MobileNewTopicScreen from './MobileNewTopicScreen.svelte'
  import type { ChannelSummary, TopicSummary } from '../types'
  import MyBotsDialog from '../MyBotsDialog.svelte'

  const access = useCowork()
  const stack = useMobileStack()!
  provideEnglish()

  let selected = $state('')
  const team = $derived(access.summary.teams.find((t) => t.id === selected) ?? access.summary.teams[0])
  const teamId = $derived(team?.id)
  const session = createTeamSession(
    access,
    () => {
      const top = screens.at(-1)
      return top?.teamId === teamId && top?.view.kind === 'channel' ? top.view.id : undefined
    },
    () => stack.back(),
  )
  const snapshot = $derived(session.snapshot)
  const error = $derived(session.error)
  const refreshSnapshot = session.calibrate
  let sheetOpen = $state(false)
  let sheet = $state<'Teams' | 'Create team' | 'Join team' | 'Create channel'>('Teams')
  let value = $state('')
  let busy = $state(false)
  let inviteOpen = $state(false)
  let bots = $state(false)
  type View =
    | { kind: 'messages' | 'settings' }
    | { kind: 'channelSettings'; id: string }
    | { kind: 'channel'; id: string; anchor?: string }
    | { kind: 'topic'; id: string; jump?: (message: string) => void }
    | { kind: 'new'; channel: ChannelSummary; source?: string; jump?: (message: string) => void }
  type Screen = { teamId: string; title: string; view: View }
  let screens = $state.raw<Screen[]>([])
  function push(title: string, view: View) {
    screens = [...screens, { teamId: team.id, title, view }]
  }
  function openTopic(topic: TopicSummary, jump?: (message: string) => void) {
    push(topic.name, {kind: 'topic', id: topic.id, jump})
  }
  function openNew(channel: ChannelSummary, source?: string, jump?: (message: string) => void) {
    push('New topic', {kind: 'new', channel, source, jump})
  }
  $effect(() => {
    if (team && selected !== team.id) selected = team.id
  })
  $effect(() => {
    if (!access.enabled) {
      if (stack.layers.length) stack.back()
      return
    }
    if (teamId) return untrack(() => session.connect(teamId))
  })
  function show(next: typeof sheet) {
    value = ''
    sheet = next
    sheetOpen = true
  }
  function openChannel(id: string, title: string) {
    push(title, {kind: 'channel', id})
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (busy || !value.trim()) return
    busy = true
    try {
      if (sheet === 'Join team') {
        const code = inviteCode(value)
        stack.back(() => void goto('/teams/join/' + code))
      } else if (sheet === 'Create team') {
        const created = await access.api.createTeam(value.trim())
        await access.summary.refresh()
        selected = created.id
        sheetOpen = false
      } else if (team) {
        const channel = await access.api.createChannel(team.id, value.trim())
        await refreshSnapshot(true)
        stack.back(() => openChannel(channel.id, '# ' + channel.name))
      }
    } catch (cause) {
      showCoworkError(cause)
    } finally {
      busy = false
    }
  }
</script>

{#snippet channelListSkeleton(kind: string)}
  <div class="rounded-panel border bg-card px-3" role="status" data-testid={`loading-${kind}`} aria-label={kind === 'dm' ? 'Loading direct messages…' : 'Loading channels…'}>
    <div class="flex min-h-[52px] items-center gap-3"><Skeleton class={kind === 'dm' ? 'size-8 rounded-full' : 'size-4'} /><Skeleton class="h-4 w-24" /></div>
  </div>
{/snippet}

{#each screens as screen (screen)}
  {@const view = screen.view}
  {@const overlayTeam = access.summary.teams.find(t => t.id === screen.teamId)}
  <MobileLayer title={view.kind === 'topic' ? '' : screen.title} dismiss={() => (screens = screens.filter(s => s !== screen))}>
    {#if !overlayTeam}<p role="status">You have left this team.</p>
    {:else if error}{@render errorAlert(error, refreshSnapshot)}
    {:else if snapshot?.team.id === overlayTeam.id}
      {#if view.kind === 'messages'}
        <MobileTeamMessagesScreen team={overlayTeam} openChannel={(id, name) => {
          if (snapshot.channels.some(c => c.id === id)) openChannel(id, name)
          else push(name, {kind: 'topic', id})
        }} />
      {:else if view.kind === 'settings' && session.snapshot}
        <TeamSettings bind:data={session.snapshot} mobile refresh={refreshSnapshot} onExit={() => stack.back()} />
      {:else if view.kind === 'channelSettings'}
        {@const channel = snapshot.channels.find(c => c.id === view.id)}
        {#if channel && snapshot.team.role === 'owner'}
          <ChannelSettings team={snapshot.team} {channel} mobile onUpdated={session.updateChannel} onArchived={() => stack.back()} />
        {/if}
      {:else if view.kind === 'channel'}
        {@const channel = snapshot.channels.find(c => c.id === view.id)}
        {#if channel?.kind === 'forum'}
          <MobileForumScreen team={overlayTeam} {channel} {session} {openTopic} openNew={() => openNew(channel)} />
        {:else}
          <MobileChannelScreen team={overlayTeam} channelId={view.id} {session} anchor={view.anchor}
            active={screens.at(-1) === screen} {openTopic} {openNew} {openChannel} />
        {/if}
      {:else if view.kind === 'topic'}
        <MobileTopicScreen team={overlayTeam} topicId={view.id} {session} {snapshot}
          jump={(parent, message) => stack.back(() => {
            if (view.jump) view.jump(message)
            else push('# ' + parent.name, {kind: 'channel', id: parent.id, anchor: message})
          })} />
      {:else if view.kind === 'new'}
        <MobileNewTopicScreen team={overlayTeam} channel={view.channel} {snapshot} source={view.source}
          created={topic => {
            if (screens.at(-1) === screen) stack.back(() => openTopic(topic, view.jump))
          }} />
      {/if}
    {:else}{@render channelListSkeleton('channel')}{/if}
  </MobileLayer>
{/each}

<div class="absolute left-16 right-16 top-[calc(env(safe-area-inset-top)+0.5rem)] flex h-11 justify-center">
  <button data-testid="team-switcher" class="flex min-h-11 min-w-0 items-center gap-2 font-semibold" disabled={!access.summary.ready} onclick={() => show('Teams')}>
    {@render teamAvatar(team?.name ?? 'T', team?.avatar_url)}
    <span class="truncate">{team?.name ?? 'Team'}</span><CaretDownIcon size={16} />
  </button>
</div>
{#if team}
  <button
    aria-label="Create channel"
    class="mobile-icon absolute right-4 top-[calc(env(safe-area-inset-top)+0.5rem)] text-xl"
    onclick={() => show('Create channel')}
  >
    <PlusIcon />
  </button>
  <MobileTeamMessagesScreen {team} preview {openChannel} />
  <nav class="divide-y rounded-panel border bg-card px-3">
    <button
      class="mobile-row"
      data-testid="team-messages"
      onclick={() => push('Team Messages', {kind: 'messages'})}
    >
      <ChatsCircleIcon />View all team messages<CaretRightIcon class="ml-auto" />
    </button>
  </nav>
  {#if error}{@render errorAlert(error, refreshSnapshot)}{/if}
  {#each ['channel', 'dm'] as kind (kind)}
    {@const rows = snapshot?.channels.filter((c) => c.kind === kind || (kind === 'channel' && c.kind === 'forum')) ?? []}
    <h2 class="mt-5 font-semibold">{kind === 'channel' ? 'Channels' : 'Direct messages'}</h2>
    {#if rows.length}<nav class="divide-y rounded-panel border bg-card px-3">
        {#each rows as channel (channel.id)}
          {@const peer = snapshot?.members.find((m) => m.user_id === channel.peer_user_id)}
          {@const name =
            kind === 'channel'
              ? (channel.kind === 'forum' ? channel.name : '# ' + channel.name)
              : (peer?.display_name ?? channel.peer_user_id ?? channel.name)}
          {@const editable = snapshot?.team.role === 'owner' && channel.kind !== 'dm'}
          <div class="flex items-center">
            <button
              class="flex min-h-[52px] min-w-0 flex-1 items-center gap-3 text-left"
              class:font-semibold={channel.unread_count > 0}
              data-testid={`team-channel-${channel.id}`}
              onclick={() => openChannel(channel.id, name)}
            >
              {#if kind === 'dm'}{@render humanAvatar(
                  peer,
                  'size-8',
                  snapshot?.online_user_ids.includes(channel.peer_user_id ?? ''),
                )}{:else if channel.kind === 'forum'}<ChatsCircleIcon aria-label="Forum" />{:else}<ChatCircleIcon />{/if}
              <span class="min-w-0 flex-1 truncate text-left">
                {name}
              </span>{#if channel.unread_count}{@render countBadge(
                  channel.unread_count,
                )}{/if}{#if !editable}<CaretRightIcon />{/if}
            </button>
            {#if editable}
              <button
                class="grid size-11 shrink-0 place-items-center bg-transparent text-muted-foreground hover:text-heading active:text-primary"
                aria-label={'Channel settings for ' + (channel.kind === 'forum' ? '' : '#') + channel.name}
                onclick={() => push('Channel settings', {kind: 'channelSettings', id: channel.id})}
              >
                <GearIcon size={20} />
              </button>
            {/if}
          </div>
          {#if channel.kind === 'channel'}
            {#each (snapshot?.recent_topics ?? []).filter(t => t.parent_channel_id === channel.id) as topic (topic.id)}
              <button class="block min-h-11 w-full truncate pl-9 text-left text-sm" onclick={() => openTopic(topic)}>{topic.name}</button>
            {/each}
          {/if}
        {/each}
      </nav>{:else if !snapshot && !error}{@render channelListSkeleton(kind)}{/if}
  {/each}
  <nav class="mt-4 divide-y rounded-panel border bg-card px-3">
    <button class="mobile-row" onclick={() => (bots = true)}>
      <RobotIcon />My Bots<CaretRightIcon class="ml-auto" />
    </button>
  </nav>
  <InviteDialog {team} bind:open={inviteOpen} />
  <MyBotsDialog bind:open={bots} {team} onSaved={refreshSnapshot} />
{:else if access.summary.error}{@render errorAlert(String(access.summary.error), () =>
    access.summary.refresh(),
  )}
{:else if !access.summary.ready}<div role="status" aria-label="Loading teams…" class="grid gap-2"><Skeleton class="my-1 h-4 w-28" /><Skeleton class="h-5 w-32" /></div>
  <div class="flex items-center rounded-panel border bg-card px-3"><Skeleton class="my-4 h-5 w-40" /></div>
  {#each ['channel','dm'] as kind (kind)}<h2 class="mt-5 font-semibold">{kind === 'dm' ? 'Direct messages' : 'Channels'}</h2>{@render channelListSkeleton(kind)}{/each}
  <div class="mt-4 flex items-center rounded-panel border bg-card px-3"><Skeleton class="my-4 h-5 w-20" /></div>
{:else}
  <p class="my-4">Chat with your team in channels and send tasks to your bots.</p>
  <button class="mobile-row" onclick={() => show('Create team')}>Create team</button>
  <button class="mobile-row" onclick={() => show('Join team')}>Join team…</button>
  <DevTeamEntry mobile />
{/if}
<Sheet.Root bind:open={sheetOpen}>
  <BottomSheet
    dismiss={() => (sheetOpen = false)}
    aria-describedby={undefined}
    class="max-h-[80dvh] overflow-auto"
  >
    <Sheet.Title class="py-3 font-semibold">{sheet}</Sheet.Title>
    {#if sheet === 'Teams'}
      {#if team}
        <div class="divide-y rounded-panel border bg-card px-3">
          {@render teamSummary(team)}
          <button
            class="mobile-row"
            data-testid="team-settings"
            onclick={() => stack.back(() => push(team.name, {kind: 'settings'}))}
          >
            <GearIcon />{team.role === 'owner' ? 'Team settings' : 'Team info'}<CaretRightIcon class="ml-auto" />
          </button>
          {#if team.role === 'owner'}<button
              class="mobile-row"
              onclick={() => stack.back(() => (inviteOpen = true))}
            >
              <UserPlusIcon />Invite members…<CaretRightIcon class="ml-auto" />
            </button>{/if}
        </div>
      {/if}
      <h3 class="my-2 mt-4 text-sm font-medium text-muted-foreground">My teams</h3>
      <div class="divide-y rounded-panel border bg-card px-3">
        {#each access.summary.teams as option (option.id)}
          <button
            class="mobile-row aria-pressed:text-primary"
            aria-pressed={team?.id === option.id}
            onclick={() => {
              selected = option.id
              sheetOpen = false
            }}
          >
            {@render teamAvatar(
              option.name,
              option.avatar_url,
            )}{option.name}{#if option.pending_inbox_count}{@render countBadge(
                option.pending_inbox_count,
                true,
              )}{/if}{#if team?.id === option.id}<CheckIcon class="ml-auto" />{/if}
          </button>
        {/each}
      </div>
      <div class="my-3 divide-y rounded-panel border bg-card px-3">
        <button class="mobile-row" onclick={() => show('Create team')}><PlusIcon />Create team</button>
        <button class="mobile-row" onclick={() => show('Join team')}><SignInIcon />Join team…</button>
      </div>
    {:else}
      <form class="grid gap-3" onsubmit={submit}>
        <div class="grid gap-2">
          <Label for="mobile-team-field">
            {sheet === 'Join team'
              ? 'Team invite link or code'
              : sheet === 'Create channel'
                ? 'Channel name'
                : 'Team name'}
          </Label><Input
            id="mobile-team-field"
            class="min-h-11"
            required
            maxlength={sheet === 'Join team' ? undefined : 100}
            bind:value
          />
        </div>
        <Button type="submit" class="h-11 w-full" disabled={busy || !value.trim()}>
          {sheet === 'Join team' ? 'View invite' : sheet}
        </Button>
      </form>
    {/if}
  </BottomSheet>
</Sheet.Root>
