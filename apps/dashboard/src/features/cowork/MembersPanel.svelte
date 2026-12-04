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
  import { onDestroy } from 'svelte'
  import { toast } from 'svelte-sonner'
  import { useCowork } from './context'
  import { currentLocale } from '$lib/i18n'
  import { Badge } from '$lib/components/ui/badge'
  import * as Item from '$lib/components/ui/item'
  import * as Avatar from '$lib/components/ui/avatar'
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
    openDm,
  }: {
    members: Members
    team: Team
    channel: ChannelSummary
    onlineUserIds: string[]
    myId: string | null
    openDm: (id: string, title: string) => void | Promise<void>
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
  let query = $state('')
  const rows = $derived(
    rosterRows(members, onlineUserIds, myId).filter((r) =>
      r.name.toLowerCase().includes(query.trim().toLowerCase()),
    ),
  )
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
  <Tabs.Root value="members" class="min-h-0 flex-1">
    <Tabs.List variant="line" class="h-12 w-full justify-start border-b px-3">
      <Tabs.Trigger value="members">Members</Tabs.Trigger><Tabs.Trigger value="info">Info</Tabs.Trigger>
    </Tabs.List>
    <Tabs.Content value="info" class="p-4 text-sm">
      <dl class="grid gap-2">
        <dt>Topic</dt>
        <dd>{channel.topic || 'No topic'}</dd>
        <dt>Created</dt>
        <dd>{new Date(channel.created_at).toLocaleDateString($currentLocale)}</dd>
        <dt>My role</dt>
        <dd>{team.role === 'owner' ? 'Owner' : 'Member'}</dd>
      </dl>
    </Tabs.Content>
    <Tabs.Content value="members" class="flex min-h-0 flex-col">
      <div class="p-3">
        <Input bind:value={query} placeholder="Search members" aria-label="Search members" />
      </div>
      <div class="flex-1 overflow-auto px-3">
        {#each [true, false] as online (online)}
          {@const group = rows.filter((r) => r.online === online)}
          <h2 class="mt-2 text-xs text-muted-foreground">{online ? 'Online' : 'Offline'} · {group.length}</h2>
          {#each group as row (row.kind + row.id)}
            {#snippet content()}
              <Item.Media class={!online ? 'opacity-55' : ''}>
                {#if row.bot}<BotAvatar
                    shape={row.bot.avatar_shape ?? 'classic'}
                    color={row.bot.avatar_color ?? 'aqua'}
                    class="size-7"
                  />
                {:else}{@render humanAvatar(row.member, 'size-7')}{/if}
              </Item.Media>
              <Item.Content><Item.Title>{row.name}</Item.Title></Item.Content>
              {#if row.member?.user_id === myId}<small>You</small>{/if}
              {#if row.member?.role === 'owner'}<Badge variant="warning">Owner</Badge>{/if}
              {#if row.tag}<Badge variant="secondary">{row.tag}</Badge>{/if}
              {#if row.bot?.work_status === 'processing'}<small class="flex items-center gap-1">
                  <span class="size-1.5 rounded-chip bg-busy"></span>Processing
                </small>
              {:else}<span class={['size-1.5 rounded-chip', online ? 'bg-idle' : 'bg-inactive']}></span>{/if}
            {/snippet}
            {@const recipient = myId && row.member?.user_id !== myId ? row.member : null}
            <Item.Root
              size="sm"
              class={[
                'min-h-11 gap-2 px-1 py-1',
                !online && 'text-muted-foreground',
                recipient && 'cursor-pointer text-left hover:bg-muted',
              ]}
            >
              {#snippet child({ props })}
                {#if recipient}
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
