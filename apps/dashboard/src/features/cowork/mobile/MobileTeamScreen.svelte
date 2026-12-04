<script lang="ts">
  import MemberSelect from '../MemberSelect.svelte'
  import { humanAvatar } from '../MembersPanel.svelte'
  import { teamAvatar, errorAlert, countBadge } from '../CoworkPresentation.svelte'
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
  let revision = $state(0)
  let sheetOpen = $state(false)
  let sheet = $state<
    'Switch team' | 'New' | 'Create team' | 'Join team' | 'Create channel' | 'Start a direct message'
  >('Switch team')
  let value = $state('')
  let busy = $state(false)
  let bots = $state(false)
  let channelId = $state('')
  let overlayTeamId = $state('')
  const overlayTeam = $derived(access.summary.teams.find((t) => t.id === overlayTeamId))
  const covered = $derived(stack.layers.filter((layer) => layer.content).length > 1)
  $effect(() => {
    if (team && selected !== team.id) selected = team.id
  })
  $effect(() => {
    const id = team?.id
    void revision
    if (!id || covered) return
    const controller = new AbortController()
    if (untrack(() => snapshot?.team.id) !== id) snapshot = undefined
    error = ''
    void access
      .cowork<TeamSnapshot>('/teams/' + id + '/snapshot', undefined, { signal: controller.signal })
      .then((data) => {
        if (!controller.signal.aborted) snapshot = data
      })
      .catch((cause) => {
        if (!controller.signal.aborted) error = String(cause)
      })
    return () => controller.abort()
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
        const dm = sheet === 'Start a direct message'
        const peer = snapshot?.members.find((member) => member.user_id === value)
        const channel = await access.cowork<ChannelSummary>(
          '/teams/' + team.id + (dm ? '/dms' : '/channels'),
          dm ? { peer_user_id: value } : { name: value.trim() },
        )
        stack.back(() =>
          openChannel(
            channel.id,
            dm ? (peer?.display_name ?? channel.peer_user_id ?? channel.name) : '# ' + channel.slug,
          ),
        )
      }
    } catch (cause) {
      toast.error(String(cause))
    } finally {
      busy = false
    }
  }
</script>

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
  <button class="flex min-h-11 min-w-0 items-center gap-2 font-semibold" onclick={() => show('Switch team')}>
    {@render teamAvatar(team?.name ?? 'T', team?.avatar_url)}
    <span class="truncate">{team?.name ?? 'Team'}</span><CaretDownIcon size={16} />
  </button>
</div>
{#if team}
  <button
    aria-label="New channel or direct message"
    class="mobile-icon absolute right-4 top-[calc(env(safe-area-inset-top)+0.5rem)] text-xl"
    onclick={() => show('New')}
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
  {#if error}{@render errorAlert(error, () => revision++)}{/if}
  {#each ['channel', 'dm'] as kind (kind)}
    {@const rows = snapshot?.channels.filter((c) => c.kind === kind) ?? []}
    <h2 class="mt-5 font-semibold">{kind === 'channel' ? 'Channels' : 'Direct messages'}</h2>
    {#if rows.length}<nav class="divide-y rounded-panel border bg-card px-3">
        {#each rows as channel (channel.id)}
          {@const peer = snapshot?.members.find((m) => m.user_id === channel.peer_user_id)}
          {@const name =
            kind === 'channel'
              ? '# ' + channel.slug
              : (peer?.display_name ?? channel.peer_user_id ?? channel.name)}
          <button
            class="mobile-row"
            class:font-semibold={channel.unread_count > 0}
            onclick={() => openChannel(channel.id, name)}
          >
            {#if kind === 'dm'}{@render humanAvatar(
                peer,
                'size-8',
                snapshot?.online_user_ids.includes(channel.peer_user_id ?? ''),
              )}{:else}<ChatCircleIcon />{/if}
            <span class="flex-1 text-left">{name}</span>{#if channel.unread_count}{@render countBadge(
                channel.unread_count,
              )}{/if}<CaretRightIcon />
          </button>
        {/each}
      </nav>{/if}
  {/each}
  <nav class="mt-4 divide-y rounded-panel border bg-card px-3">
    <button class="mobile-row" onclick={() => (bots = true)}>
      <RobotIcon />My Bots<CaretRightIcon class="ml-auto" />
    </button>
    <a href={'/teams/' + team.slug + '/settings'} class="mobile-row">
      <GearIcon />Team settings<CaretRightIcon class="ml-auto" />
    </a>
  </nav>
  <MyBotsDialog
    bind:open={bots}
    {team}
    onSaved={() => {
      revision++
    }}
  />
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
    {#if sheet === 'Switch team'}
      {#each access.summary.teams as option (option.id)}
        <button
          class="mobile-row aria-pressed:text-primary"
          aria-pressed={team?.id === option.id}
          onclick={() => {
            selected = option.id
            sheetOpen = false
          }}
        >
          {option.name}{#if option.pending_inbox_count}{@render countBadge(
              option.pending_inbox_count,
              true,
            )}{/if}{#if team?.id === option.id}<CheckIcon class="ml-auto" />{/if}
        </button>
      {/each}
      <button class="mobile-row" onclick={() => show('Create team')}>Create team</button>
      <button class="mobile-row" onclick={() => show('Join team')}>Join team…</button>
    {:else if sheet === 'New'}
      <button class="mobile-row" onclick={() => show('Create channel')}>Create channel</button>
      <button class="mobile-row" onclick={() => show('Start a direct message')}>
        Start a direct message
      </button>
    {:else}
      <form class="grid gap-3" onsubmit={submit}>
        {#if sheet === 'Start a direct message'}
          <MemberSelect
            bind:value
            members={snapshot?.members.filter((m) => m.user_id !== access.userId) ?? []}
            online={snapshot?.online_user_ids ?? []}
          />
        {:else}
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
        {/if}
        <Button type="submit" class="h-11 w-full" disabled={busy || !value.trim()}>
          {sheet === 'Join team' ? 'View invite' : sheet}
        </Button>
      </form>
    {/if}
  </BottomSheet>
</Sheet.Root>
