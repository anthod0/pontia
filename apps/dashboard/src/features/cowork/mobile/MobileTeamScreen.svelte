<script lang="ts">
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
  let selected = $state('')
  const team = $derived(
    access.summary.teams.find((t) => t.id === selected) ?? access.summary.teams[0],
  )
  let snapshot = $state.raw<TeamSnapshot>()
  let error = $state('')
  let revision = $state(0)
  let sheetOpen = $state(false)
  let sheet = $state<'切换团队' | '新建' | '创建团队' | '加入团队' | '创建频道' | '发起私聊'>(
    '切换团队',
  )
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
    stack.open({ title, content: channelScreen })
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (busy || !value.trim()) return
    busy = true
    try {
      if (sheet === '加入团队') {
        const match = value.trim().match(/^(?:https?:\/\/[^/]+\/teams\/join\/)?([\w-]+)\/?$/)
        if (!match) throw new Error('请输入团队邀请链接或邀请码')
        stack.back(() => void goto('/teams/join/' + match[1]))
      } else if (sheet === '创建团队') {
        const created = await access.cowork<{ id: string }>('/teams', { name: value.trim() })
        await access.summary.refresh()
        selected = created.id
        sheetOpen = false
      } else if (team) {
        const dm = sheet === '发起私聊'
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
      你已离开这个团队
    </p>{/if}
{/snippet}
{#snippet messagesScreen()}
  {#if overlayTeam}<MobileTeamMessagesScreen team={overlayTeam} {openChannel} />{:else}<p
      role="status"
    >
      你已离开这个团队
    </p>{/if}
{/snippet}

<div
  class="absolute left-16 right-16 top-[calc(env(safe-area-inset-top)+0.5rem)] flex h-11 justify-center"
>
  <button
    class="flex min-h-11 min-w-0 items-center gap-2 font-semibold"
    onclick={() => show('切换团队')}
  >
    {#if team?.avatar_url}<img src={team.avatar_url} alt="" class="size-8 rounded-field" />
    {:else}<span
        class="grid size-8 shrink-0 place-content-center rounded-field bg-primary/10 text-primary"
      >
        {team?.name.slice(0, 1) ?? '团'}
      </span>{/if}
    <span class="truncate">{team?.name ?? '团队'}</span> ⌄
  </button>
</div>
{#if team}
  <button
    aria-label="新建频道或私聊"
    class="mobile-icon absolute right-4 top-[calc(env(safe-area-inset-top)+0.5rem)] text-xl"
    onclick={() => show('新建')}
  >
    +
  </button>
  <MobileTeamMessagesScreen {team} preview {openChannel} />
  <button
    class="mobile-row text-primary"
    onclick={() => {
      overlayTeamId = team.id
      stack.open({ title: '团队消息', content: messagesScreen })
    }}
  >
    查看全部团队消息
  </button>
  {#if error}<p role="alert">{error}</p>
    <button class="min-h-11" onclick={() => revision++}>重试</button>{/if}
  {#each ['channel', 'dm'] as kind (kind)}
    <h2 class="mt-5 font-semibold">{kind === 'channel' ? '频道' : '私聊'}</h2>
    {#each snapshot?.channels.filter((c) => c.kind === kind) ?? [] as channel (channel.id)}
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
        {#if kind === 'dm'}<span
            class="relative grid size-8 place-items-center rounded-chip bg-muted"
          >
            {#if peer?.avatar_url}<img
                class="size-full rounded-chip"
                alt=""
                src={peer.avatar_url}
              />{:else}{name.slice(0, 1)}{/if}
            {#if snapshot?.online_user_ids.includes(channel.peer_user_id ?? '')}<span
                class="absolute bottom-0 right-0 size-2 rounded-chip bg-success"
                role="img"
                aria-label="在线"
              ></span>{/if}
          </span>{/if}
        {name}{#if channel.unread_count}<small
            class="ml-auto rounded-chip bg-primary/10 px-2 text-primary"
          >
            {channel.unread_count}
          </small>{/if}
      </button>
    {/each}
  {/each}
  <button class="mobile-row mt-4" onclick={() => (bots = true)}>我的 Bot</button>
  <a href={'/teams/' + team.slug + '/settings'} class="mobile-row">团队设置</a>
  <MyBotsDialog
    bind:open={bots}
    {team}
    onSaved={() => {
      revision++
    }}
  />
{:else if access.summary.error}<p role="alert">{String(access.summary.error)}</p>
  <button class="min-h-11" onclick={() => access.summary.refresh()}>重试</button>
{:else}
  <p class="my-4">和团队成员在频道里讨论，把任务交给自己的 Bot。</p>
  <button class="mobile-row" onclick={() => show('创建团队')}>创建团队</button>
  <button class="mobile-row" onclick={() => show('加入团队')}>加入团队…</button>
{/if}
<Sheet.Root bind:open={sheetOpen}>
  <BottomSheet
    dismiss={() => (sheetOpen = false)}
    aria-describedby={undefined}
    class="max-h-[80dvh] overflow-auto"
  >
    <Sheet.Title class="py-3 font-semibold">{sheet}</Sheet.Title>
    {#if sheet === '切换团队'}
      {#each access.summary.teams as option (option.id)}
        <button
          class="mobile-row"
          aria-pressed={team?.id === option.id}
          onclick={() => {
            selected = option.id
            sheetOpen = false
          }}
        >
          {option.name}{#if option.pending_inbox_count}<small
              class="ml-auto rounded-chip bg-warning/15 px-2 text-warning"
            >
              {option.pending_inbox_count}
            </small>{/if}
        </button>
      {/each}
      <button class="mobile-row" onclick={() => show('创建团队')}>创建团队</button>
      <button class="mobile-row" onclick={() => show('加入团队')}>加入团队…</button>
    {:else if sheet === '新建'}
      <button class="mobile-row" onclick={() => show('创建频道')}>创建频道</button>
      <button class="mobile-row" onclick={() => show('发起私聊')}>发起私聊</button>
    {:else}
      <form class="grid gap-3" onsubmit={submit}>
        {#if sheet === '发起私聊'}
          <label>
            选择成员<select
              class="block min-h-11 w-full rounded-field border px-3"
              bind:value
              required
            >
              <option value="">请选择</option>
              {#each snapshot?.members.filter((m) => m.user_id !== access.userId) ?? [] as member (member.user_id)}
                <option value={member.user_id}>{member.display_name ?? member.user_id}</option>
              {/each}
            </select>
          </label>
        {:else}
          <label>
            {sheet === '加入团队'
              ? '团队邀请链接或邀请码'
              : sheet === '创建频道'
                ? '频道名称'
                : '团队名称'}
            <input
              class="block min-h-11 w-full rounded-field border px-3"
              required
              maxlength={sheet === '加入团队' ? undefined : 100}
              bind:value
            />
          </label>
        {/if}
        <button
          class="min-h-11 rounded-field bg-primary text-primary-foreground"
          disabled={busy || !value.trim()}
        >
          {sheet === '加入团队' ? '查看邀请' : sheet}
        </button>
      </form>
    {/if}
  </BottomSheet>
</Sheet.Root>
