<script lang="ts">
  import { toast } from 'svelte-sonner'
  import * as Tabs from '$lib/components/ui/tabs'
  import * as Dialog from '$lib/components/ui/dialog'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { useDashboardHost } from '../../device/hostContext'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import type { Members, Team } from './types'
  import type { Bot } from '../../api/types'
  import { useCowork } from './context'

  const { cowork } = useCowork()
  let {
    members,
    team,
    refresh,
    myId,
  }: { members: Members; team: Team; refresh: () => Promise<void>; myId?: string } = $props()
  const host = useDashboardHost()
  let query = $state('')
  let open = $state(false)
  let loading = $state(false)
  let busy = $state(false)
  let invite = $state('')
  let selected = $state<string[]>([])
  let choices = $state<{ device: string; deviceName: string; bot: Bot }[]>([])
  const rows = $derived(
    [
      ...members.members.map((m) => ({
        id: m.user_id,
        name: m.display_name ?? m.user_id,
        bot: false,
        tag: m.role === 'owner' ? 'Owner' : '',
      })),
      ...members.bots.map((b) => ({
        id: b.id,
        name: b.name,
        bot: true,
        tag:
          b.owner_user_id === myId
            ? '你的 Bot'
            : (members.members.find((m) => m.user_id === b.owner_user_id)?.display_name ?? '成员') +
              ' 的 Bot',
      })),
    ]
      .sort((a, b) => a.name.localeCompare(b.name))
      .filter((row) => row.name.toLowerCase().includes(query.toLowerCase())),
  )
  async function configure() {
    open = true
    loading = true
    selected = []
    choices = []
    try {
      choices = (
        await Promise.all(
          host.devices.map(async (d) => {
            const bots =
              d.state === 'online' && d.runtime
                ? await d.runtime.api.listBots()
                : (d.runtime?.queryClient.getQueryData<Bot[]>(['bots']) ?? [])
            return bots.map((bot) => ({ device: d.id, deviceName: d.name, bot }))
          }),
        )
      )
        .flat()
        .sort((a, b) => a.deviceName.localeCompare(b.deviceName) || a.bot.name.localeCompare(b.bot.name))
    } catch (e) {
      toast.error(String(e))
    } finally {
      loading = false
    }
  }
  async function save() {
    busy = true
    try {
      for (const item of choices.filter((c) => selected.includes(c.device + '/' + c.bot.bot_id))) {
        await cowork('/teams/' + team.id + '/bots', {
          device_id: item.device,
          local_bot_id: item.bot.bot_id,
          name: item.bot.name,
        })
      }
      open = false
      await refresh()
    } catch (e) {
      toast.error(String(e))
    } finally {
      busy = false
    }
  }
  async function generate() {
    busy = true
    try {
      const { code } = await cowork<{ code: string }>('/teams/' + team.id + '/invites', {})
      invite = location.origin + '/teams/join/' + code
    } catch (e) {
      toast.error(String(e))
    } finally {
      busy = false
    }
  }
</script>

<aside class="flex w-[300px] shrink-0 flex-col border-l bg-card">
  <Tabs.Root value="members" class="min-h-0 flex-1">
    <Tabs.List variant="line" class="h-12 w-full justify-start border-b px-3">
      <Tabs.Trigger value="members">成员</Tabs.Trigger><Tabs.Trigger value="info">信息</Tabs.Trigger>
    </Tabs.List>
    <Tabs.Content value="info" class="p-4 text-sm">
      <dl class="grid gap-2">
        <dt>频道</dt>
        <dd># general</dd>
        <dt>团队</dt>
        <dd>{team.name}</dd>
        <dt>我的角色</dt>
        <dd>{team.role === 'owner' ? 'Owner' : '成员'}</dd>
      </dl>
    </Tabs.Content>
    <Tabs.Content value="members" class="flex min-h-0 flex-col">
      <div class="p-3"><Input bind:value={query} placeholder="搜索成员" aria-label="搜索成员" /></div>
      <div class="flex-1 overflow-auto px-3">
        {#each rows as row (row.id)}
          <div class="flex h-11 items-center gap-2 text-sm">
            {#if row.bot}<BotAvatar shape="classic" color="aqua" class="size-7" />
            {:else}<span class="grid size-7 place-content-center rounded-full bg-muted">
                {row.name.slice(0, 1)}
              </span>{/if}
            <span>{row.name}</span>{#if row.tag}<small class="rounded-field bg-muted px-2">
                {row.tag}
              </small>{/if}
          </div>
        {/each}
      </div>
    </Tabs.Content>
  </Tabs.Root>
  <div class="grid gap-2 border-t p-3">
    <Button variant="outline" onclick={configure}>拉入我的 Bot</Button>
    {#if team.role === 'owner'}
      {#if invite}<Input readonly value={invite} aria-label="邀请链接" /><Button
          onclick={async () => {
            try {
              await navigator.clipboard.writeText(invite)
              toast.success('链接已复制')
            } catch {
              toast.error('请选中链接复制')
            }
          }}
        >
          复制邀请链接
        </Button>
      {:else}<Button disabled={busy} onclick={generate}>生成邀请链接</Button>{/if}
    {/if}
  </div>
</aside>
<Dialog.Root bind:open>
  <Dialog.Content>
    <Dialog.Header>
      <Dialog.Title>我的 Bot</Dialog.Title><Dialog.Description>
        将选中的 Bot 拉入 {team.name}
      </Dialog.Description>
    </Dialog.Header>
    {#if loading}<p>正在加载…</p>{:else if !choices.length}<p>没有可拉入的 Bot</p>{/if}
    {#each choices as item (item.device + '/' + item.bot.bot_id)}<label class="flex items-center gap-2">
        <input type="checkbox" bind:group={selected} value={item.device + '/' + item.bot.bot_id} /><BotAvatar
          shape={item.bot.avatar_shape}
          color={item.bot.avatar_color}
          class="size-7"
        />{item.bot.name}<small>{item.deviceName}</small>
      </label>{/each}
    <Dialog.Footer>
      <Button variant="outline" onclick={() => (open = false)}>取消</Button><Button
        disabled={busy || !selected.length}
        onclick={save}
      >
        拉入团队
      </Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
