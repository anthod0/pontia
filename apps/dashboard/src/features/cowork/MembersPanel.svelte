<script module lang="ts">
  import type { Members, TeamMember, ChannelSummary, Team } from './types'
  export { humanAvatar }
  export function rosterRows(roster: Members, onlineUserIds: string[], myId: string | null) {
    const humans = roster.members.map((member) => ({
      kind: 'user' as const,
      id: member.user_id,
      name: member.display_name ?? member.user_id,
      online: onlineUserIds.includes(member.user_id),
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
  import * as Tabs from '$lib/components/ui/tabs'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  let {
    members,
    team,
    channel,
    onlineUserIds,
    myId,
    openBots,
  }: {
    members: Members
    team: Team
    channel: ChannelSummary
    onlineUserIds: string[]
    myId: string | null
    openBots: () => void
  } = $props()
  let query = $state('')
  const rows = $derived(
    rosterRows(members, onlineUserIds, myId).filter((r) =>
      r.name.toLowerCase().includes(query.trim().toLowerCase()),
    ),
  )
</script>

{#snippet humanAvatar(member: TeamMember | undefined, size: string)}
  <span
    aria-hidden="true"
    class={[
      'inline-grid shrink-0 place-items-center overflow-hidden rounded-chip bg-muted text-muted-foreground',
      size,
    ]}
  >
    {#if member?.avatar_url}<img alt="" class="size-full object-cover" src={member.avatar_url} />
    {:else}{(member?.display_name ?? member?.user_id ?? 'Member').slice(0, 1)}{/if}
  </span>
{/snippet}

<aside class="flex w-[300px] shrink-0 flex-col border-l bg-card">
  <Tabs.Root value="members" class="min-h-0 flex-1">
    <Tabs.List variant="line" class="h-12 w-full justify-start border-b px-3">
      <Tabs.Trigger value="members">Members</Tabs.Trigger><Tabs.Trigger value="info">Info</Tabs.Trigger>
    </Tabs.List>
    <Tabs.Content value="info" class="p-4 text-sm">
      <dl class="grid gap-2">
        <dt>Topic</dt>
        <dd>{channel.topic || 'No topic'}</dd>
        <dt>Created</dt>
        <dd>{new Date(channel.created_at).toLocaleString('en')}</dd>
        <dt>My role</dt>
        <dd>{team.role === 'owner' ? 'Owner' : 'Member'}</dd>
      </dl>
    </Tabs.Content>
    <Tabs.Content value="members" class="flex min-h-0 flex-col">
      <div class="p-3"><Input bind:value={query} placeholder="Search members" aria-label="Search members" /></div>
      <div class="flex-1 overflow-auto px-3">
        {#each [true, false] as online (online)}
          {@const group = rows.filter((r) => r.online === online)}
          <h2 class="mt-2 text-xs text-muted-foreground">{online ? 'Online' : 'Offline'} · {group.length}</h2>
          {#each group as row (row.kind + row.id)}
            <div class={['flex h-11 items-center gap-2 text-sm', !online && 'text-muted-foreground']}>
              <span class:opacity-55={!online}>
                {#if row.bot}<BotAvatar
                    shape={row.bot.avatar_shape ?? 'classic'}
                    color={row.bot.avatar_color ?? 'aqua'}
                    class="size-7"
                  />
                {:else}{@render humanAvatar(row.member, 'size-7')}{/if}
              </span>
              {row.name}
              {#if row.member?.user_id === myId}<small>You</small>{/if}
              {#if row.member?.role === 'owner'}<small class="rounded-chip bg-warning/10 px-2 text-warning">
                  Owner
                </small>{/if}
              {#if row.tag}<small class="rounded-field bg-muted px-1">{row.tag}</small>{/if}
              {#if row.bot?.work_status === 'processing'}<small class="ml-auto text-primary">Processing</small>
              {:else if online}<span class="ml-auto size-2 rounded-chip bg-success"></span>{/if}
            </div>
          {/each}
        {/each}
      </div>
    </Tabs.Content>
  </Tabs.Root>
  <div class="grid gap-2 border-t p-3">
    <Button variant="outline" onclick={openBots}>Add my bots</Button>
    {#if team.role === 'owner'}<Button href={'/teams/' + team.slug + '/settings#invites'}>
        Invite members
      </Button>{/if}
  </div>
</aside>
