<script module lang="ts">
  import type {
    Team,
    TeamSnapshot,
    ChannelSummary,
    ChannelMessage,
    Members,
    RequestCard,
    InboxItem,
  } from './types'
  type Card = RequestCard<string | null>
  export function requestIdentity(card: Card, roster: Members) {
    const bot =
      card.mention_kind === 'user' ? undefined : roster.bots.find((b) => b.id === card.target_team_bot_id)
    const owner = roster.members.find(
      (m) => m.user_id === (card.mention_kind === 'user' ? card.target_user_id : bot?.owner_user_id),
    )
    return {
      bot,
      owner,
      name: card.mention_kind === 'user' ? (owner?.display_name ?? '成员') : (bot?.name ?? 'Bot'),
    }
  }
  const reasons: Record<string, string> = {
    rejected: '已忽略',
    withdrawn: '已撤回',
    timeout: '已超时',
    source_deleted: '原消息已删除',
    bot_unbound: 'Bot 已移出',
    sender_removed: '发送者已离开',
    default_changed: '默认 Bot 已更换',
    channel_archived: '频道已归档',
  }
  export function closeReason(reason: string | null) {
    return reasons[reason ?? 'rejected'] ?? '已关闭'
  }
</script>

<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { replaceState, goto } from '$app/navigation'
  import { page } from '$app/state'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import { useDashboardHost } from '../../device/hostContext'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { useCowork, CoworkError, hasReceipt } from './context'
  import MembersPanel, { humanAvatar } from './MembersPanel.svelte'
  import MessageBody from './MessageBody.svelte'
  import Composer from './Composer.svelte'
  import MyBotsDialog from './MyBotsDialog.svelte'

  const access = useCowork(),
    host = useDashboardHost()
  let {
    team,
    channel,
    snapshot,
    revision,
    calibrate,
  }: {
    team: Team
    channel: ChannelSummary
    snapshot: TeamSnapshot
    revision: number
    calibrate: () => Promise<void>
  } = $props()
  const path = $derived('/teams/' + team.id)
  const channelPath = $derived(path + '/channels/' + channel.id)
  const messagesPath = $derived(channelPath + '/messages')
  const myId = $derived(access.userId)
  const member = (id: string | null) => snapshot.members.find((m) => m.user_id === id)
  const userName = (id: string) => member(id)?.display_name ?? id
  const peer = $derived(member(channel.peer_user_id))
  const title = $derived(channel.kind === 'dm' ? (peer?.display_name ?? channel.peer_user_id ?? '成员') : '# ' + channel.name)
  const hasBot = $derived(snapshot.bots.some((b) => b.owner_user_id === myId))
  const invited = $derived(team.role !== 'owner' || snapshot.members.length > 1)
  let dismissed = $state(false)
  let botsOpen = $state(false)
  let dialog = $state<'' | 'topic' | 'archive' | 'delete'>('')
  let topic = $state('')
  let editId = $state('')
  let draft = $state('')
  let deleteId = $state('')
  let busy = $state(false)
  let showMembers = $derived(page.url.searchParams.get('members') !== '0')
  let feed: HTMLElement
  let messages = $state.raw<ChannelMessage<string | null>[]>([])
  type Batch = { messages: typeof messages; sync_seq: number }
  let feedSync = $state(0)
  let olderAvailable = $state(false)
  let loading = $state(true)
  let error = $state('')
  let inbox = $state.raw<InboxItem[]>([])
  const lifetime = new AbortController()
  let version = 0
  let reading = false
  let readSeq = -1
  let feedReady = false
  let fetchingOlder = false
  onMount(() => () => lifetime.abort())
  async function refresh() {
    const request = ++version
    const firstSeq = messages[0]?.seq
    try {
      const opts = { signal: lifetime.signal }
      const [batch, owned] = await Promise.all([
        access.cowork<Batch>(messagesPath, undefined, opts),
        access.cowork<{ items: InboxItem[] }>('/inbox?status=pending&team_id=' + team.id, undefined, opts),
      ])
      let rows = batch.messages
      let more = rows.length === 50
      const anchor = !feedReady && page.url.hash.startsWith('#message-') ? page.url.hash.slice(9) : ''
      while (
        request === version &&
        more &&
        ((firstSeq && rows[0].seq > firstSeq) || (anchor && !rows.some((m) => m.id === anchor)))
      ) {
        const earlier = await access.cowork<Batch>(messagesPath + '?cursor=' + rows[0].seq, undefined, opts)
        rows = [...earlier.messages, ...rows]
        more = earlier.messages.length === 50
      }
      if (request !== version || lifetime.signal.aborted) return
      const follow = !messages.length || feed.scrollHeight - feed.scrollTop - feed.clientHeight < 64
      if (firstSeq && rows[0]?.seq < firstSeq) {
        rows = rows.filter((m) => m.seq >= firstSeq)
        more = true
      }
      const pagedDuringRefresh = firstSeq ? messages.filter((m) => m.seq < firstSeq) : []
      if (pagedDuringRefresh.length) more = olderAvailable
      messages = [...pagedDuringRefresh, ...rows]
      feedSync = batch.sync_seq
      inbox = owned.items
      olderAvailable = more
      error = ''
      await tick()
      if (lifetime.signal.aborted) return
      const target = anchor && document.getElementById('message-' + anchor)
      if (target) target.scrollIntoView({ block: 'center' })
      else if (follow) feed.scrollTop = feed.scrollHeight
      feedReady = true
      void markVisible()
    } catch (e) {
      if (request === version && !lifetime.signal.aborted) error = String(e)
    } finally {
      if (request === version) loading = false
    }
  }
  $effect(() => {
    void revision
    untrack(() => {
      void refresh()
    })
  })
  async function older() {
    if (fetchingOlder || !messages.length) return
    fetchingOlder = true
    const first = messages[0].seq
    try {
      const batch = await access.cowork<Batch>(messagesPath + '?cursor=' + first, undefined, {
        signal: lifetime.signal,
      })
      if (messages[0]?.seq !== first || lifetime.signal.aborted) return
      const height = feed.scrollHeight
      messages = [...batch.messages, ...messages]
      olderAvailable = batch.messages.length === 50
      await tick()
      if (!lifetime.signal.aborted) feed.scrollTop += feed.scrollHeight - height
    } catch (e) {
      if (!lifetime.signal.aborted) toast.error(String(e))
    } finally {
      fetchingOlder = false
    }
  }
  async function markVisible() {
    if (!feed || !feedReady || document.hidden || reading || lifetime.signal.aborted) return
    const { top, bottom } = feed.getBoundingClientRect()
    const visible = Array.from(feed.querySelectorAll<HTMLElement>('article[data-seq]'))
      .reverse()
      .find((el) => {
        const rect = el.getBoundingClientRect()
        return rect.top < bottom && rect.bottom > top
      })
    const seq = Number(visible?.dataset.seq ?? 0)
    if ((!visible && messages.length) || (readSeq >= 0 && seq <= Math.max(readSeq, channel.last_read_seq)))
      return
    reading = true
    try {
      await access.cowork(channelPath + '/read', { seq }, { signal: lifetime.signal })
      readSeq = seq
      await Promise.all([calibrate(), access.summary.refresh()])
    } catch (e) {
      if (!lifetime.signal.aborted) toast.error(String(e))
      return
    } finally {
      reading = false
    }
    void markVisible()
  }
  async function mutate(operation: () => Promise<void>) {
    if (busy) return
    busy = true
    try {
      await operation()
      if (!lifetime.signal.aborted) await Promise.all([refresh(), calibrate(), access.summary.refresh()])
    } catch (e) {
      toast.error(
        e instanceof CoworkError && e.status === 409 ? '请求状态已变更，请查看最新消息' : String(e),
      )
      if (!lifetime.signal.aborted) await refresh()
    } finally {
      busy = false
    }
  }
  function deliver(card: Card, item: InboxItem) {
    return mutate(async () => {
      await access.deliver(host, item, { ...card, target_team_bot_id: item.target_team_bot_id })
      toast.success('已投递')
    })
  }
  function resolveRequest(card: Card, action: 'withdraw' | 'dismiss') {
    return mutate(() => access.cowork(path + '/requests/' + card.request_id + '/' + action, {}))
  }
  function saveEdit(id: string) {
    return mutate(async () => {
      await access.cowork(messagesPath + '/' + id, { body: draft }, { method: 'PATCH' })
      editId = ''
    })
  }
  function confirmAction() {
    return mutate(async () => {
      if (dialog === 'topic') await access.cowork(channelPath, { topic }, { method: 'PATCH' })
      else if (dialog === 'delete')
        await access.cowork(messagesPath + '/' + deleteId, undefined, { method: 'DELETE' })
      else if (dialog === 'archive') {
        await access.cowork(channelPath, undefined, { method: 'DELETE' })
        await goto('/teams/' + team.slug)
      }
      dialog = ''
    })
  }
  function toggleMembers() {
    const url = new URL(page.url)
    url.searchParams.set('members', showMembers ? '0' : '1')
    replaceState(url, page.state)
  }
</script>

<svelte:document onvisibilitychange={markVisible} />
<main class="flex min-w-0 flex-1 flex-col bg-surface">
  <header class="flex h-14 shrink-0 items-center gap-3 border-b bg-card px-5">
    {#if channel.kind === 'dm'}{@render humanAvatar(peer, 'size-6')}<span
        role="img"
        aria-label={snapshot.online_user_ids.includes(peer?.user_id ?? '') ? '在线' : '离线'}
        class={[
          'size-2 rounded-chip',
          snapshot.online_user_ids.includes(peer?.user_id ?? '') ? 'bg-success' : 'bg-muted-foreground',
        ]}
      ></span>{/if}
    <h1 class="shrink-0 font-semibold">{title}</h1>
    <span class="flex-1 truncate text-sm text-muted-foreground">{channel.topic}</span>
    {#if team.role === 'owner' && channel.kind === 'channel'}<Button
        variant="ghost"
        size="sm"
        onclick={() => {
          topic = channel.topic ?? ''
          dialog = 'topic'
        }}
      >
        编辑主题
      </Button>
      {#if !channel.is_default}<Button variant="ghost" size="sm" onclick={() => (dialog = 'archive')}>
          归档频道
        </Button>{/if}
    {/if}
    <Button variant="ghost" size="sm" onclick={toggleMembers} aria-label="成员" aria-expanded={showMembers}>
      <span class="flex -space-x-2">
        {#each snapshot.members.slice(0, 4) as person (person.user_id)}{@render humanAvatar(
            person,
            'size-6 border border-card',
          )}{/each}
      </span>{snapshot.members.length}
    </Button>
  </header>
  {#if channel.is_default && !team.onboarding_dismissed_at && !dismissed && !(hasBot && invited)}
    <section
      class="flex flex-wrap items-center gap-3 border-b bg-card px-5 py-2 text-sm"
      aria-label="团队上手清单"
    >
      <strong>创建团队 ✓</strong>
      {#if team.role === 'owner'}<a class="text-primary" href={'/teams/' + team.slug + '/settings#invites'}>
          邀请成员 {invited ? '✓' : ''}
        </a>{/if}
      <Button size="sm" variant="outline" onclick={() => (botsOpen = true)}>
        拉入我的 Bot {hasBot ? '✓' : ''}
      </Button>
      <Button
        size="sm"
        variant="ghost"
        class="ml-auto"
        disabled={busy}
        onclick={() =>
          mutate(async () => {
            await access.cowork(path + '/onboarding/dismiss', {})
            dismissed = true
          })}
      >
        关闭清单
      </Button>
    </section>
  {/if}
  {#if error}<div role="alert" class="px-4 text-destructive">
      {error}
      <Button size="sm" variant="ghost" onclick={refresh}>重试</Button>
    </div>{/if}
  <div class="min-h-0 flex-1 overflow-auto p-5" bind:this={feed} onscroll={markVisible}>
    <div class="mx-auto grid max-w-3xl gap-4">
      {#if olderAvailable}<Button variant="ghost" onclick={older}>加载更早的消息</Button>{/if}
      {#if !messages.length && !error}<p class="text-sm text-muted-foreground">
          {loading ? '正在加载消息…' : '还没有消息'}
        </p>{/if}
      {#each messages as message (message.id)}
        {@const sender = member(message.sender_user_id)}
        {@const bot = snapshot.bots.find((b) => b.id === message.sender_team_bot_id)}
        <article id={'message-' + message.id} data-seq={message.seq} class="flex gap-3">
          {#if message.sender_team_bot_id}<BotAvatar
              shape={bot?.avatar_shape ?? 'classic'}
              color={bot?.avatar_color ?? 'aqua'}
              class="size-9"
            />
          {:else}{@render humanAvatar(sender, 'size-9')}{/if}
          <div class="min-w-0 flex-1 text-sm">
            <strong>
              {message.sender_team_bot_id ? (bot?.name ?? 'Bot') : userName(message.sender_user_id)}
            </strong>
            {#if message.sender_team_bot_id}<small class="rounded-field bg-muted px-1">
                {message.sender_user_id === myId
                  ? '你的 Bot'
                  : userName(message.sender_user_id) + ' 的 Bot'}
              </small>{/if}
            <time class="ml-2 text-xs text-muted-foreground">
              {new Date(message.created_at).toLocaleString()}
            </time>
            {#if !message.deleted_at && message.sender_user_id === myId && message.kind !== 'system'}
              <button
                class="ml-2 text-xs text-muted-foreground"
                onclick={() => {
                  editId = message.id
                  draft = message.body
                }}
              >
                编辑
              </button>
              <button
                class="ml-2 text-xs text-muted-foreground"
                onclick={() => {
                  deleteId = message.id
                  dialog = 'delete'
                }}
              >
                删除
              </button>
            {/if}
            {#if message.source_request_id}
              {@const original = messages.find((m) =>
                m.requests.some((r) => r.request_id === message.source_request_id),
              )}
              {#if original}<blockquote class="my-1 truncate border-l-2 pl-2 text-muted-foreground">
                  ↩ 回复 {userName(original.sender_user_id)}：{original.deleted_at
                    ? '此消息已删除'
                    : original.body}
                </blockquote>{/if}
            {/if}
            {#if editId === message.id && !message.deleted_at}
              <textarea
                aria-label="编辑消息"
                maxlength="16000"
                class="w-full rounded-field border p-2"
                bind:value={draft}></textarea>
              <Button size="sm" disabled={busy || !draft.trim()} onclick={() => saveEdit(message.id)}>
                保存
              </Button><Button size="sm" variant="ghost" onclick={() => (editId = '')}>取消</Button>
            {:else}<MessageBody {message} members={snapshot} {myId} />{/if}
            {#each message.requests as originalCard (originalCard.request_id)}
              {@const card =
                (snapshot.sync_seq >= feedSync &&
                  snapshot.active_requests.find((r) => r.request_id === originalCard.request_id)) ||
                originalCard}
              {@const target = requestIdentity(card, snapshot)}
              {@const mine =
                inbox.find((i) => i.request_id === card.request_id) ??
                access.summary.pendingItems.find((i) => i.request_id === card.request_id)}
              {@const pendingReceipt = hasReceipt(card.request_id)}
              <div class="mt-1.5 flex min-h-7 flex-wrap items-center gap-2 text-xs">
                {#if message.requests.length > 1}{#if target.bot}<BotAvatar
                      shape={target.bot.avatar_shape ?? 'classic'}
                      color={target.bot.avatar_color ?? 'aqua'}
                      class="size-4"
                    />
                  {:else}{@render humanAvatar(target.owner, 'size-4')}{/if}{target.name}{/if}
                {#if card.status === 'pending'}
                  <span class="rounded-chip bg-warning/10 px-2 text-warning">
                    {pendingReceipt
                      ? '回执待提交'
                      : mine &&
                          card.is_self_trigger &&
                          !host.devices.some((d) => d.id === mine.target_device_id && d.state === 'online')
                        ? '设备离线，未投递'
                        : mine
                          ? '等待你确认'
                          : '等待' + (target.owner?.display_name ?? '主人') + '确认'}
                  </span>
                  {#if mine}
                    {#if !pendingReceipt}<Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onclick={() => resolveRequest(card, 'dismiss')}
                      >
                        忽略
                      </Button>{/if}
                    <Button size="sm" disabled={busy} onclick={() => deliver(originalCard, mine)}>
                      {pendingReceipt ? '重试回执' : '发给 Bot'}
                    </Button>
                  {/if}
                  {#if message.sender_user_id === myId}<Button
                      size="sm"
                      variant="ghost"
                      disabled={busy}
                      onclick={() => resolveRequest(card, 'withdraw')}
                    >
                      撤回
                    </Button>{/if}
                {:else if card.status === 'returned'}
                  {@const reply = messages.find((m) => m.source_request_id === card.request_id)}
                  <span class="text-success">结果已回传</span>{#if reply}
                    · <a class="text-primary" href={'#message-' + reply.id}>查看回复</a>{/if}
                {:else if card.status === 'delivered'}
                  {#if target.bot?.work_status === 'processing'}<BotAvatar
                      working
                      shape={target.bot.avatar_shape ?? 'classic'}
                      color={target.bot.avatar_color ?? 'aqua'}
                      class="size-4"
                    /><span class="text-primary">处理中</span>
                  {:else}<span class="text-primary">已投递</span>{/if}
                  {#if card.local_reply_count}<span>{card.local_reply_count} 条新回复</span>{/if}
                {:else}<span class="text-muted-foreground">{closeReason(card.close_reason)}</span>{/if}
              </div>
            {/each}
          </div>
        </article>
      {/each}
    </div>
  </div>
  <div class="px-4">
    <Composer
      path={messagesPath}
      teamId={team.id}
      label={title}
      members={snapshot}
      onlineUserIds={snapshot.online_user_ids}
      {refresh}
    />
  </div>
</main>
{#if showMembers}<MembersPanel
    {team}
    {channel}
    members={snapshot}
    onlineUserIds={snapshot.online_user_ids}
    {myId}
    openBots={() => (botsOpen = true)}
  />{/if}
<MyBotsDialog {team} bind:open={botsOpen} onSaved={calibrate} />
<Dialog.Root
  open={!!dialog}
  onOpenChange={(open) => {
    if (!open) dialog = ''
  }}
>
  <Dialog.Content>
    <Dialog.Header>
      <Dialog.Title>
        {dialog === 'topic' ? '编辑主题' : dialog === 'archive' ? '归档频道？' : '删除这条消息？'}
      </Dialog.Title>
    </Dialog.Header>
    {#if dialog === 'topic'}<Input aria-label="频道主题" bind:value={topic} />{/if}
    <Dialog.Footer>
      <Button variant="outline" onclick={() => (dialog = '')}>取消</Button><Button
        disabled={busy}
        onclick={confirmAction}
      >
        {dialog === 'topic' ? '保存' : dialog === 'archive' ? '归档' : '删除'}
      </Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
