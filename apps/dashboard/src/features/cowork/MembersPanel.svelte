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
          ? '你的 Bot'
          : (roster.members.find((m) => m.user_id === bot.owner_user_id)?.display_name ?? '成员') +
            ' 的 Bot',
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
    {:else}{(member?.display_name ?? member?.user_id ?? '成员').slice(0, 1)}{/if}
  </span>
{/snippet}

<aside class="flex w-[300px] shrink-0 flex-col border-l bg-card">
  <Tabs.Root value="members" class="min-h-0 flex-1">
    <Tabs.List variant="line" class="h-12 w-full justify-start border-b px-3">
      <Tabs.Trigger value="members">成员</Tabs.Trigger><Tabs.Trigger value="info">信息</Tabs.Trigger>
    </Tabs.List>
    <Tabs.Content value="info" class="p-4 text-sm">
      <dl class="grid gap-2">
        <dt>主题</dt>
        <dd>{channel.topic || '暂无主题'}</dd>
        <dt>创建时间</dt>
        <dd>{new Date(channel.created_at).toLocaleString()}</dd>
        <dt>我的角色</dt>
        <dd>{team.role === 'owner' ? 'Owner' : '成员'}</dd>
      </dl>
      <p class="mt-4 text-muted-foreground">频道内容在服务端加密，Pontia 在技术上可以读取。</p>
    </Tabs.Content>
    <Tabs.Content value="members" class="flex min-h-0 flex-col">
      <div class="p-3"><Input bind:value={query} placeholder="搜索成员" aria-label="搜索成员" /></div>
      <div class="flex-1 overflow-auto px-3">
        {#each [true, false] as online (online)}
          {@const group = rows.filter((r) => r.online === online)}
          <h2 class="mt-2 text-xs text-muted-foreground">{online ? '在线' : '离线'} · {group.length}</h2>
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
              {#if row.member?.user_id === myId}<small>你</small>{/if}
              {#if row.member?.role === 'owner'}<small class="rounded-chip bg-warning/10 px-2 text-warning">
                  Owner
                </small>{/if}
              {#if row.tag}<small class="rounded-field bg-muted px-1">{row.tag}</small>{/if}
              {#if row.bot?.work_status === 'processing'}<small class="ml-auto text-primary">处理中</small>
              {:else if online}<span class="ml-auto size-2 rounded-chip bg-success"></span>{/if}
            </div>
          {/each}
        {/each}
      </div>
    </Tabs.Content>
  </Tabs.Root>
  <div class="grid gap-2 border-t p-3">
    <Button variant="outline" onclick={openBots}>拉入我的 Bot</Button>
    {#if team.role === 'owner'}<Button href={'/teams/' + team.slug + '/settings#invites'}>
        邀请成员
      </Button>{/if}
  </div>
</aside>
