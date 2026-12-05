<script module lang="ts">
  import type { Members, TeamMember, ChannelSummary, Team, PresencePreference } from './types'
  export { humanAvatar }
  export function rosterRows(roster: Members, onlineUserIds: string[], myId: string | null, myPreference?: PresencePreference) {
    const humans = roster.members.map((member) => ({
      kind: 'user' as const,
      id: member.user_id,
      name: member.display_name ?? member.user_id,
      online: member.user_id === myId && myPreference ? myPreference === 'online' : onlineUserIds.includes(member.user_id),
      member,
      bot: null,
      tag: '',
    }))
    const bots = roster.bots.map((bot) => ({
      kind: 'team_bot' as const,
      id: bot.id,
      name: bot.name,
      online: bot.work_status !== 'offline',
      member: null,
      bot,
      tag:
        bot.owner_user_id === myId
          ? 'Your bot'
          : (roster.members.find((m) => m.user_id === bot.owner_user_id)?.display_name ?? 'Member') +
            '’s bot',
    }))
    return [...humans, ...bots].sort(
      (a, b) => Number(b.online) - Number(a.online) || a.name.localeCompare(b.name),
    )
  }
</script>

<script lang="ts">
  import PresencePicker from './PresencePicker.svelte'
  import type { TeamPresence } from './presence.svelte'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import { t } from '$lib/i18n'
  import { onDestroy } from 'svelte'
  import { toast } from 'svelte-sonner'
  import { useCowork } from './context'
  import { Badge } from '$lib/components/ui/badge'
  import * as Item from '$lib/components/ui/item'
  import * as Avatar from '$lib/components/ui/avatar'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  let {
    members,
    team,
    onlineUserIds,
    presence,
    preference,
    mobile = false,
    myId,
    openBots,
    openInvite,
    openDm,
  }: {
    members: Members
    team: Team
    onlineUserIds: string[]
    presence: TeamPresence
    preference: PresencePreference
    mobile?: boolean
    myId: string | null
    openDm: (id: string, title: string) => void | Promise<void>
    openInvite: () => void
    openBots: () => void
  } = $props()
  const access = useCowork()
  const lifetime = new AbortController()
  onDestroy(() => lifetime.abort())
  let opening = $state(false)
  async function message(peer: TeamMember) {
    if (opening) return
    opening = true
    try {
      const dm = await access.cowork<ChannelSummary>(
        '/teams/' + team.id + '/dms',
        { peer_user_id: peer.user_id },
        { signal: lifetime.signal },
      )
      if (!lifetime.signal.aborted) await openDm(dm.id, peer.display_name ?? peer.user_id)
    } catch (cause) {
      if (!lifetime.signal.aborted) toast.error(String(cause))
    } finally {
      opening = false
    }
  }
  const selected = $derived(presence.pending ?? preference)
  let query = $state('')
  const rows = $derived(
    rosterRows(members, onlineUserIds, myId, selected).filter((r) =>
      r.name.toLowerCase().includes(query.trim().toLowerCase()),
    ),
  )
  const list = $derived([true, false].flatMap((online) => {
    const group = rows.filter((row) => row.online === online)
    return [{ kind: 'heading' as const, id: String(online), online, count: group.length }, ...group]
  }))
</script>

{#snippet humanAvatar(member: TeamMember | undefined, size: string, online?: boolean)}
  <Avatar.Root class={size}>
    {#if member?.avatar_url}<Avatar.Image src={member.avatar_url} alt="" />{/if}
    <Avatar.Fallback>{(member?.display_name ?? member?.user_id ?? 'Member').slice(0, 1)}</Avatar.Fallback>
    {#if online !== undefined}<Avatar.Badge
        role="img"
        aria-label={online ? 'Online' : 'Offline'}
        class={online ? 'size-1.5! bg-idle' : 'size-1.5! bg-inactive'}
      />{/if}
  </Avatar.Root>
{/snippet}

<aside class="flex w-[300px] shrink-0 flex-col border-l bg-card">
  <h2 class="flex h-12 shrink-0 items-center border-b px-3 text-sm font-medium">Members</h2>
  <div class="p-3">
    <Input bind:value={query} placeholder="Search members" aria-label="Search members" />
  </div>
  <div class="flex-1 overflow-auto px-3">
    {#each list as row (row.kind + row.id)}
      {@const online = row.online}
      {#if row.kind === 'heading'}
        <h3 class="mt-2 text-xs text-muted-foreground">{online ? 'Online' : 'Offline'} · {row.count}</h3>
      {:else}
        {@const self = row.kind === 'user' && row.id === myId}
        {#snippet content()}
          <Item.Media class={!online && !self ? 'opacity-55' : ''}>
            {#if row.bot}<BotAvatar
                shape={row.bot.avatar_shape ?? 'classic'}
                color={row.bot.avatar_color ?? 'aqua'}
                class="size-7"
              />
            {:else}{@render humanAvatar(row.member, 'size-7')}{/if}
          </Item.Media>
          <Item.Content>
            <Item.Title>
              {row.name}
              {#if row.member?.role === 'owner'}<Badge variant="warning">Owner</Badge>{/if}
              {#if row.tag}<Badge variant="secondary">{row.tag}</Badge>{/if}
            </Item.Title>
            {#if self}
              <small class="flex items-center gap-1 text-xs text-muted-foreground">
                {$t(selected === 'online' ? 'presence.selfOnline' : 'presence.selfInvisible')}<CaretDownIcon class="size-2.5" />
              </small>
            {/if}
          </Item.Content>
          {#if row.bot?.work_status === 'processing'}<small class="flex items-center gap-1">
              <span class="size-1.5 rounded-chip bg-busy"></span>Processing
            </small>
          {:else if self && !online}<span class="size-2 rounded-full border-2 border-inactive"></span>
          {:else}<span class={[row.bot ? 'size-1.5' : 'size-2', 'rounded-chip', online ? 'bg-idle' : 'bg-inactive']}></span>{/if}
        {/snippet}
        {@const recipient = myId && row.member?.user_id !== myId ? row.member : null}
        <Item.Root
          size="sm"
          class={[
            'min-h-11 gap-2 px-1 py-1',
            !online && !self && 'text-muted-foreground',
            (recipient || self) && 'cursor-pointer text-left hover:bg-muted data-[state=open]:bg-muted',
          ]}
        >
          {#snippet child({ props })}
            {#if self}
              <PresencePicker {team} {mobile} {presence} preference={selected} rowClass={String(props.class)}>
                {@render content()}
              </PresencePicker>
            {:else if recipient}
              <button
                {...props}
                type="button"
                title={'Message ' + row.name}
                aria-label={'Message ' + row.name}
                disabled={opening}
                onclick={() => message(recipient)}
              >{@render content()}</button>
            {:else}
              <div {...props}>{@render content()}</div>
            {/if}
          {/snippet}
        </Item.Root>
      {/if}
    {/each}
  </div>
  <div class="grid gap-2 border-t p-3">
    <Button variant="outline" onclick={openBots}>Add my bots</Button>
    {#if team.role === 'owner'}<Button onclick={openInvite}>
        Invite members
      </Button>{/if}
  </div>
</aside>
