<script lang="ts">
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
  import { toast } from 'svelte-sonner'
  import { useCowork } from '../context'
  import type { ChannelSummary, TeamSnapshot } from '../types'
  import MobileTeamMessagesScreen from './MobileTeamMessagesScreen.svelte'
  import MobileChannelScreen from './MobileChannelScreen.svelte'
  import MyBotsDialog from '../MyBotsDialog.svelte'

  const access = useCowork()
  const stack = useMobileStack()!
  provideEnglish()

  let selected = $state('')
  const team = $derived(access.summary.teams.find((t) => t.id === selected) ?? access.summary.teams[0])
  let snapshot = $state.raw<TeamSnapshot>()
  let error = $state('')
  let request: AbortController | undefined
  let sheetOpen = $state(false)
  let sheet = $state<'Teams' | 'Create team' | 'Join team' | 'Create channel'>('Teams')
  let value = $state('')
  let busy = $state(false)
  let inviteOpen = $state(false)
  let bots = $state(false)
  let channelId = $state('')
  let overlayTeamId = $state('')
  const overlayTeam = $derived(access.summary.teams.find((t) => t.id === overlayTeamId))
  const covered = $derived(stack.layers.filter((layer) => layer.content).length > 1)
  $effect(() => {
    if (team && selected !== team.id) selected = team.id
  })
  async function refreshSnapshot() {
    request?.abort()
    const controller = new AbortController()
    request = controller
    const id = team.id
    if (snapshot?.team.id !== id) snapshot = undefined
    error = ''
    try {
      const data = await access.cowork<TeamSnapshot>('/teams/' + id + '/snapshot', undefined, {
        signal: controller.signal,
      })
      if (!controller.signal.aborted) snapshot = data
    } catch (cause) {
      if (!controller.signal.aborted) error = String(cause)
    }
  }
  $effect(() => {
    if (!access.enabled) {
      if (stack.layers.length) stack.back()
      return
    }
    const id = team?.id
    if (id && (!covered || untrack(() => snapshot?.team.id) !== id)) untrack(() => void refreshSnapshot())
    return () => request?.abort()
  })
  function show(next: typeof sheet) {
    value = ''
    sheet = next
    sheetOpen = true
  }
  function openChannel(id: string, title: string) {
    if (!covered) overlayTeamId = team.id
    channelId = id
    stack.open({ backLabel: 'Back', title, content: channelScreen })
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (busy || !value.trim()) return
    busy = true
    try {
      if (sheet === 'Join team') {
        const match = value.trim().match(/^(?:https?:\/\/[^/]+\/teams\/join\/)?([\w-]+)\/?$/)
        if (!match) throw new Error('Enter a team invite link or code.')
        stack.back(() => void goto('/teams/join/' + match[1]))
      } else if (sheet === 'Create team') {
        const created = await access.cowork<{ id: string }>('/teams', { name: value.trim() })
        await access.summary.refresh()
        selected = created.id
        sheetOpen = false
      } else if (team) {
        const channel = await access.cowork<ChannelSummary>('/teams/' + team.id + '/channels', {
          name: value.trim(),
        })
        stack.back(() => openChannel(channel.id, '# ' + channel.name))
      }
    } catch (cause) {
      toast.error(String(cause))
    } finally {
      busy = false
    }
  }
</script>

{#snippet settingsScreen()}
  {#if !overlayTeam}<p role="status">You have left this team.</p>
  {:else if error}{@render errorAlert(error, refreshSnapshot)}
  {:else if snapshot?.team.id === overlayTeam.id}
    <TeamSettings bind:data={snapshot} mobile refresh={refreshSnapshot} onExit={() => stack.back()} />
  {:else}<p role="status">Loading team settings…</p>{/if}
{/snippet}
{#snippet channelSettingsScreen()}
  {@const channel = snapshot?.channels.find((c) => c.id === channelId)}
  {#if overlayTeam && snapshot?.team.id === overlayTeam.id && snapshot.team.role === 'owner' && channel?.kind === 'channel'}
    <ChannelSettings
      team={snapshot.team}
      {channel}
      mobile
      onUpdated={(updated) => {
        if (snapshot)
          snapshot = {
            ...snapshot,
            channels: snapshot.channels.map((c) => (c.id === updated.id ? updated : c)),
          }
      }}
      onArchived={() => stack.back()}
    />
  {/if}
{/snippet}
{#snippet channelScreen()}
  {#if overlayTeam}<MobileChannelScreen team={overlayTeam} {channelId} />{:else}<p role="status">
      You have left this team.
    </p>{/if}
{/snippet}
{#snippet messagesScreen()}
  {#if overlayTeam}<MobileTeamMessagesScreen team={overlayTeam} {openChannel} />{:else}<p role="status">
      You have left this team.
    </p>{/if}
{/snippet}

<div class="absolute left-16 right-16 top-[calc(env(safe-area-inset-top)+0.5rem)] flex h-11 justify-center">
  <button class="flex min-h-11 min-w-0 items-center gap-2 font-semibold" onclick={() => show('Teams')}>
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
      onclick={() => {
        overlayTeamId = team.id
        stack.open({ backLabel: 'Back', title: 'Team Messages', content: messagesScreen })
      }}
    >
      <ChatsCircleIcon />View all team messages<CaretRightIcon class="ml-auto" />
    </button>
  </nav>
  {#if error}{@render errorAlert(error, refreshSnapshot)}{/if}
  {#each ['channel', 'dm'] as kind (kind)}
    {@const rows = snapshot?.channels.filter((c) => c.kind === kind) ?? []}
    <h2 class="mt-5 font-semibold">{kind === 'channel' ? 'Channels' : 'Direct messages'}</h2>
    {#if rows.length}<nav class="divide-y rounded-panel border bg-card px-3">
        {#each rows as channel (channel.id)}
          {@const peer = snapshot?.members.find((m) => m.user_id === channel.peer_user_id)}
          {@const name =
            kind === 'channel'
              ? '# ' + channel.name
              : (peer?.display_name ?? channel.peer_user_id ?? channel.name)}
          {@const editable = snapshot?.team.role === 'owner' && channel.kind === 'channel'}
          <div class="flex items-center">
            <button
              class="flex min-h-[52px] min-w-0 flex-1 items-center gap-3 text-left"
              class:font-semibold={channel.unread_count > 0}
              onclick={() => openChannel(channel.id, name)}
            >
              {#if kind === 'dm'}{@render humanAvatar(
                  peer,
                  'size-8',
                  snapshot?.online_user_ids.includes(channel.peer_user_id ?? ''),
                )}{:else}<ChatCircleIcon />{/if}
              <span class="min-w-0 flex-1 truncate text-left">
                {name}
              </span>{#if channel.unread_count}{@render countBadge(
                  channel.unread_count,
                )}{/if}{#if !editable}<CaretRightIcon />{/if}
            </button>
            {#if editable}
              <button
                class="grid size-11 shrink-0 place-items-center bg-transparent text-muted-foreground hover:text-heading active:text-primary"
                aria-label={'Channel settings for #' + channel.name}
                onclick={() => {
                  overlayTeamId = team.id
                  channelId = channel.id
                  stack.open({
                    singleLineTitle: () => 'Channel settings',
                    backLabel: 'Back',
                    content: channelSettingsScreen,
                  })
                }}
              >
                <GearIcon size={20} />
              </button>
            {/if}
          </div>
        {/each}
      </nav>{/if}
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
{:else}
  <p class="my-4">Chat with your team in channels and send tasks to your bots.</p>
  <button class="mobile-row" onclick={() => show('Create team')}>Create team</button>
  <button class="mobile-row" onclick={() => show('Join team')}>Join team…</button>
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
            onclick={() =>
              stack.back(() => {
                overlayTeamId = team.id
                stack.open({
                  singleLineTitle: () => overlayTeam?.name ?? '',
                  backLabel: 'Back',
                  content: settingsScreen,
                })
              })}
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
