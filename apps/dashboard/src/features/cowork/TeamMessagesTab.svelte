<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity'
  import { toast } from 'svelte-sonner'
  import TrayIcon from 'phosphor-svelte/lib/TrayIcon'
  import * as Select from '$lib/components/ui/select'
  import { formatRelativeTime } from '$lib/format'
  import { currentLocale } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { useDashboardHost } from '../../device/hostContext'
  import { useCowork } from './context'
  import DeliveryCard from './DeliveryCard.svelte'
  import type { InboxItem } from './types'

  let {
    currentDeviceId,
    currentBotId,
  }: { currentDeviceId?: string; currentBotId?: string } = $props()
  const host = useDashboardHost()
  const { summary, deliver, cowork } = useCowork()
  const busy = new SvelteSet<string>()
  const removed = new SvelteSet<string>()
  let filter = $state('all')
  const team = $derived(summary.teams.find(team => team.id === filter))
  const inboxUrl = $derived(team ? '/teams/' + encodeURIComponent(team.slug) : '/teams')
  function current(item: InboxItem) {
    return currentBotId === item.target_local_bot_id &&
      (!currentDeviceId || currentDeviceId === item.target_device_id)
  }
  const pending = $derived(summary.pendingItems
    .filter(item => (!team || item.team_id === team.id) && !removed.has(item.request_id))
    .sort((a, b) => Number(current(b)) - Number(current(a))))
  const attention = $derived(summary.attentionItems.filter(item => !team || item.team_id === team.id))

  async function act(item: InboxItem, send: boolean) {
    if (busy.has(item.request_id)) return
    busy.add(item.request_id)
    try {
      if (send) {
        const device = host.devices.find(d => d.id === item.target_device_id)
        const message = await deliver(host, item, { ...item, close_reason: null })
        toast.success(`已发给 ${item.target_bot_name}`, {
          action: device && {
            label: '查看',
            onClick: () => void navigate(
              '/bots/' + encodeURIComponent(item.target_local_bot_id),
              { message },
              { scope: '/' + device.handle },
            ),
          },
        })
      } else {
        await cowork(`/teams/${item.team_id}/requests/${item.request_id}/dismiss`, {}, { method: 'POST' })
      }
      removed.add(item.request_id)
      await summary.refresh()
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error))
    } finally {
      busy.delete(item.request_id)
    }
  }
</script>

<div class="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-contain p-3 text-sm">
  <div class="flex items-center justify-between gap-2">
    <Select.Root type="single" bind:value={filter}>
      <Select.Trigger aria-label="筛选团队" class="rounded-chip">{team?.name ?? '全部团队'}</Select.Trigger>
      <Select.Content>
        <Select.Item value="all" label="全部团队" />
        {#each summary.teams as t (t.id)}<Select.Item value={t.id} label={t.name} />{/each}
      </Select.Content>
    </Select.Root>
    <a class="text-primary" href="/teams">打开团队页面 ↗</a>
  </div>
  <section class="grid gap-2">
    <header class="flex items-center justify-between gap-2"><h3 class="font-semibold">待投递 · {pending.length}</h3><small class="text-muted-foreground">确认后发送给你的 Bot</small></header>
    {#each pending.slice(0, 5) as item (item.request_id)}
      {@const device = host.devices.find(d => d.id === item.target_device_id)}
      <DeliveryCard
        {item}
        teamName={summary.teams.find(t => t.id === item.team_id)?.name ?? ''}
        deviceName={device?.name ?? item.target_device_id}
        online={device?.state === 'online'}
        currentBot={current(item)}
        busy={busy.has(item.request_id)}
        onDeliver={item => act(item, true)}
        onDismiss={item => act(item, false)}
      />
    {:else}
      <div class="grid justify-items-center gap-1 py-5 text-muted-foreground"><TrayIcon size={24} /><strong>没有待投递的消息</strong><small>团队成员发给你的 Bot 的请求会显示在这里。</small></div>
    {/each}
    {#if pending.length > 5}<a href={inboxUrl} class="text-primary">在团队页面查看其余 {pending.length - 5} 条</a>{/if}
  </section>
  <section class="grid gap-2">
    <header class="flex items-center justify-between gap-2"><h3 class="font-semibold">@提醒 · {attention.length}</h3><small class="text-muted-foreground">点击在团队页面打开</small></header>
    {#each attention as item (item.id)}
      {@const origin = summary.teams.find(t => t.id === item.team_id)}
      {#if origin}
        <a href={`/teams/${encodeURIComponent(origin.slug)}/c/${encodeURIComponent(item.channel_id)}#message-${encodeURIComponent(item.message_id)}`} class="flex items-start gap-2 rounded-item p-2 hover:bg-muted">
          <span class="grid size-6 shrink-0 place-content-center rounded-chip bg-muted">{item.actor_display_name.slice(0, 1)}</span>
          <div class="min-w-0 flex-1">
            <div class="text-xs text-muted-foreground"><strong>{item.actor_display_name}</strong> 在 {origin.name} · #{item.channel_name} {item.attention_kind === 'dm' ? '私聊你' : '提到你'} · {formatRelativeTime(item.created_at, $currentLocale)}
              {#if item.unread_count > 0}<span aria-label="未读" role="img" class="inline-block size-[7px] rounded-chip bg-primary"></span>{/if}
            </div>
            <p class="whitespace-pre-wrap break-words">{#each item.preview_text.split(/(@你)/) as part}{#if part === '@你'}<mark class="rounded-chip bg-warning/15 px-1 text-warning">{part}</mark>{:else}{part}{/if}{/each}</p>
          </div>
          <span aria-hidden="true">↗</span>
        </a>
      {/if}
    {/each}
  </section>
</div>
