<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { useDashboardHost } from '../../device/hostContext'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { useCowork, CoworkError, hasReceipt } from './context'
  import type { Team, Members, ChannelMessage, InboxItem, RequestCard } from './types'
  import MembersPanel from './MembersPanel.svelte'
  import { replaceState } from '$app/navigation'
  import { page } from '$app/state'
  import MessageBody from './MessageBody.svelte'
  import Composer from './Composer.svelte'

  const access = useCowork()
  const { cowork } = access
  let { team }: { team: Team } = $props()
  const host = useDashboardHost()
  const path = $derived('/teams/' + team.id)
  const messagesPath = $derived(path + '/channels/' + team.last_channel_id + '/messages')
  let messages = $state<ChannelMessage[]>([])
  let members = $state<Members>({ members: [], bots: [] })
  let inbox = $state<InboxItem[]>([])
  let sync: number | undefined
  let loading = $state(true)
  let error = $state('')
  let hasOlder = $state(false)
  let action = $state('')
  let retryReceipt = $state('')
  let feed: HTMLElement
  let showMembers = $state(new URLSearchParams(location.search).get('members') !== '0')
  let active = true
  let polling: Promise<void> | undefined
  type Batch = { messages: ChannelMessage[]; sync_seq: number; request_updates: RequestCard[] }
  const userName = (id: string) => members.members.find((m) => m.user_id === id)?.display_name ?? id
  const botName = (id: string) => members.bots.find((b) => b.id === id)?.name ?? 'Bot'
  const myId = $derived(access.userId ?? undefined)

  async function read() {
    try {
      const initial = sync === undefined
      const after = messages.at(-1)?.seq ?? 0
      const [batch, roster, owned] = await Promise.all([
        cowork<Batch>(messagesPath + (initial ? '' : `?after_seq=${after}&after_sync_seq=${sync}`)),
        cowork<Members>(path + '/members'),
        cowork<{ items: InboxItem[] }>('/inbox?status=pending&team_id=' + team.id),
      ])
      if (!active) return
      const follow = initial || feed.scrollHeight - feed.scrollTop - feed.clientHeight < 64
      members = roster
      inbox = owned.items
      if (initial) hasOlder = batch.messages.length === 50
      for (const update of batch.request_updates) {
        const card = messages
          .find((m) => m.id === update.source_message_id)
          ?.requests.find((r) => r.request_id === update.request_id)
        if (card) Object.assign(card, update)
      }
      messages.push(...batch.messages)
      sync = batch.sync_seq
      error = ''
      await tick()
      if (active && follow) feed.scrollTop = feed.scrollHeight
    } catch (e) {
      if (active) error = String(e)
    } finally {
      loading = false
    }
  }
  function refresh() {
    return (polling ??= read().finally(() => {
      polling = undefined
    }))
  }
  async function refreshAfterWrite() {
    await polling
    await refresh()
  }
  async function older() {
    if (loading) return
    loading = true
    try {
      const batch = await cowork<Batch>(messagesPath + '?cursor=' + messages[0].seq)
      const height = feed.scrollHeight
      messages.unshift(...batch.messages)
      hasOlder = batch.messages.length === 50
      await tick()
      feed.scrollTop += feed.scrollHeight - height
    } catch (e) {
      toast.error(String(e))
    } finally {
      loading = false
    }
  }
  onMount(() => {
    void refresh()
    const timer = setInterval(() => {
      if (document.visibilityState === 'visible') void refresh()
    }, 5000)
    return () => {
      active = false
      clearInterval(timer)
    }
  })
  async function act(card: RequestCard, item: InboxItem, send: boolean) {
    if (action) return
    action = card.request_id
    try {
      if (send) await access.deliver(host, item, card)
      else await cowork(path + '/requests/' + card.request_id + '/dismiss', {})
      toast.success(send ? '已发给 ' + botName(card.target_team_bot_id) : '已忽略')
    } catch (e) {
      toast.error(e instanceof CoworkError && e.status === 409 ? '请求状态已变更，请查看最新消息' : String(e))
    } finally {
      retryReceipt = hasReceipt(card.request_id) ? card.request_id : ''
      await refreshAfterWrite()
      action = ''
    }
  }
  function toggleMembers() {
    showMembers = !showMembers
    const url = new URL(location.href)
    url.searchParams.set('members', showMembers ? '1' : '0')
    replaceState(url, page.state)
  }
</script>

<main class="flex min-w-0 flex-1 flex-col bg-surface">
  <header class="flex h-14 shrink-0 items-center gap-3 border-b bg-card px-5">
    <h1 class="flex-1 font-semibold"># general</h1>
    <Button variant="ghost" size="sm" onclick={refresh}>刷新</Button><Button
      variant="outline"
      size="sm"
      onclick={toggleMembers}
      aria-expanded={showMembers}
    >
      成员 · {members.members.length || team.member_count}
    </Button>
  </header>
  {#if error}<p role="alert" class="px-4 text-destructive">{error}</p>{/if}
  <div class="min-h-0 flex-1 overflow-auto p-5" bind:this={feed}>
    <div class="mx-auto grid max-w-3xl gap-4">
      {#if hasOlder}<Button variant="ghost" disabled={loading} onclick={older}>加载更早的消息</Button>{/if}
      {#if !messages.length && !error}<p class="text-sm text-muted-foreground">
          {loading ? '正在加载消息…' : '频道里还没有消息'}
        </p>{/if}
      {#each messages as message (message.id)}
        {@const bot = message.sender_team_bot_id}
        {@const sender = bot ? botName(bot) : userName(message.sender_user_id)}
        <article id={'message-' + message.id} class="flex gap-3">
          {#if bot}<BotAvatar shape="classic" color="aqua" class="size-9" />{:else}<span
              class="grid size-9 shrink-0 place-content-center rounded-full bg-muted"
            >
              {sender.slice(0, 1)}
            </span>{/if}
          <div class="min-w-0 flex-1 text-sm">
            <strong>{sender}</strong>
            {#if bot}<small class="rounded-field bg-muted px-1">
                {message.sender_user_id === myId ? '你的 Bot' : userName(message.sender_user_id) + ' 的 Bot'}
              </small>{/if}
            <time class="ml-2 text-xs text-muted-foreground">
              {new Date(message.created_at).toLocaleString()}
            </time>
            {#if message.source_request_id}
              {@const original = messages.find((m) =>
                m.requests.some((r) => r.request_id === message.source_request_id),
              )}
              {#if original}<blockquote class="my-1 truncate border-l-2 pl-2 text-muted-foreground">
                  ↩ 回复 {userName(original.sender_user_id)}：{original.body}
                </blockquote>{/if}
            {/if}
            <MessageBody {message} bots={members.bots} />
            {#each message.requests as card (card.request_id)}
              {@const mine = inbox.find((i) => i.request_id === card.request_id)}
              {@const owner = members.bots.find((b) => b.id === card.target_team_bot_id)?.owner_user_id}
              {@const pendingReceipt = retryReceipt === card.request_id || hasReceipt(card.request_id)}
              <div class="mt-1.5 flex min-h-7 items-center gap-2 text-xs">
                {#if message.requests.length > 1}<span>{botName(card.target_team_bot_id)}</span>{/if}
                {#if card.status === 'pending'}
                  <span class="rounded-full bg-warning/10 px-2 py-0.5 text-warning">
                    {pendingReceipt
                      ? '回执待提交'
                      : mine
                        ? '等待你确认'
                        : '等待' + (owner ? userName(owner) : '主人') + '确认'}
                  </span>
                  {#if mine}
                    {#if !pendingReceipt}<Button
                        variant="outline"
                        size="sm"
                        disabled={!!action}
                        onclick={() => act(card, mine, false)}
                      >
                        忽略
                      </Button>{/if}
                    <Button size="sm" disabled={!!action} onclick={() => act(card, mine, true)}>
                      {pendingReceipt ? '重试回执' : '发给 Bot'}
                    </Button>
                  {/if}
                {:else if card.status === 'returned'}
                  <span class="rounded-full bg-success/10 px-2 text-success">结果已回传</span>
                  {@const reply = messages.find((m) => m.source_request_id === card.request_id)}
                  {#if reply}<a href={'#message-' + reply.id}>查看回复</a>{/if}
                {:else if card.status === 'delivered'}<span
                    class="rounded-full bg-primary/10 px-2 text-primary"
                  >
                    已投递
                  </span>
                {:else}<span class="rounded-full bg-muted px-2">
                    {card.close_reason === 'timeout'
                      ? '已超时'
                      : card.close_reason === 'bot_unbound'
                        ? 'Bot 已移出'
                        : '已忽略'}
                  </span>{/if}
              </div>
            {/each}
          </div>
        </article>
      {/each}
    </div>
  </div>
  <div class="px-4"><Composer path={messagesPath} {members} refresh={refreshAfterWrite} /></div>
</main>
{#if showMembers}<MembersPanel {team} {members} refresh={refreshAfterWrite} {myId} />{/if}
