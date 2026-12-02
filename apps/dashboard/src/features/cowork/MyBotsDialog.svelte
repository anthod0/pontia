<script lang="ts">
  import { untrack } from 'svelte'
  import { toast } from 'svelte-sonner'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import * as Select from '$lib/components/ui/select'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { Button } from '$lib/components/ui/button'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { useDashboardHost } from '../../device/hostContext'
  import type { Bot } from '../../api/types'
  import { useCowork } from './context'
  import type { DefaultBot, Members, Team } from './types'

  let {
    open = $bindable(false),
    team,
    onSaved,
  }: {
    open?: boolean
    team: Team
    onSaved?: () => void | Promise<void>
  } = $props()
  const access = useCowork(),
    host = useDashboardHost()
  const path = $derived('/teams/' + team.id)
  type Choice = Pick<Bot, 'name' | 'avatar_shape' | 'avatar_color'> & {
    device_id: string
    local_bot_id: string
  }
  const key = (bot: Pick<Choice, 'device_id' | 'local_bot_id'>) =>
    bot.device_id + '/' + bot.local_bot_id
  const device = (id: string) => host.devices.find((d) => d.id === id)
  let choices = $state<Choice[]>([])
  let joined = $state<Record<string, string>>({})
  let selected = $state<string[]>([])
  let previous = $state<DefaultBot>({ bot: null, pending_proxy_count: 0 })
  const original = $derived(previous.bot ? key(previous.bot) : 'none')
  let defaultKey = $state('none')
  const defaultChoice = $derived(choices.find((c) => key(c) === defaultKey))
  let ready = $state(false),
    busy = $state(false),
    confirm = $state(false),
    error = $state('')

  async function load(base: string, signal: AbortSignal) {
    ready = false
    error = ''
    try {
      const [members, current, lists] = await Promise.all([
        access.cowork<Members>(base + '/members', undefined, { signal }),
        access.cowork<DefaultBot>(base + '/me/default-bot', undefined, { signal }),
        Promise.all(
          host.devices.map(async (d) => {
            const bots =
              d.state === 'online' && d.runtime
                ? await d.runtime.queryClient.fetchQuery({
                    queryKey: ['bots'],
                    queryFn: ({ signal }) => d.runtime!.api.listBots(signal),
                  })
                : (d.runtime?.queryClient.getQueryData<Bot[]>(['bots']) ?? [])
            return bots.map((bot) => ({
              device_id: d.id,
              local_bot_id: bot.bot_id,
              name: bot.name,
              avatar_shape: bot.avatar_shape,
              avatar_color: bot.avatar_color,
            }))
          }),
        ),
      ])
      if (signal.aborted) return
      const available = new Map(lists.flat().map((c) => [key(c), c]))
      const mine = members.bots.filter((b) => b.owner_user_id === access.userId)
      const bindings: Record<string, string> = {}
      for (const bot of [...mine, ...(current.bot ? [current.bot] : [])]) {
        if (!bot.device_id || !bot.local_bot_id) continue
        const choice = {
          device_id: bot.device_id,
          local_bot_id: bot.local_bot_id,
          name: bot.name,
          avatar_shape: bot.avatar_shape ?? 'classic',
          avatar_color: bot.avatar_color ?? 'aqua',
        }
        if (!available.has(key(choice))) available.set(key(choice), choice)
        if (mine.some((member) => member.id === bot.id)) bindings[key(choice)] = bot.id
      }
      choices = [...available.values()].sort(
        (a, b) =>
          (device(a.device_id)?.name ?? a.device_id).localeCompare(
            device(b.device_id)?.name ?? b.device_id,
          ) || a.name.localeCompare(b.name),
      )
      joined = bindings
      selected = Object.keys(bindings)
      previous = current
      defaultKey = current.bot ? key(current.bot) : 'none'
      ready = true
    } catch (cause) {
      if (!signal.aborted) error = String(cause)
    }
  }
  let lifetime: AbortSignal | undefined
  $effect(() => {
    if (!open) return
    const controller = new AbortController(),
      base = path
    lifetime = controller.signal
    confirm = false
    busy = false
    untrack(() => {
      void load(base, controller.signal)
    })
    return () => controller.abort()
  })

  async function save() {
    if (busy || !ready) return
    busy = true
    const base = path,
      session = lifetime,
      bindings = joined
    const included = new Set(selected)
    const newDefault = defaultKey === original ? undefined : (defaultChoice ?? { bot: null })
    try {
      for (const choice of choices) {
        const id = key(choice)
        if (included.has(id) && !bindings[id]) {
          const added = await access.cowork<{ id: string }>(base + '/bots', choice)
          bindings[id] = added.id
        } else if (!included.has(id) && bindings[id]) {
          await access.cowork(base + '/bots/' + bindings[id], undefined, { method: 'DELETE' })
          delete bindings[id]
        }
      }
      if (newDefault !== undefined)
        await access.cowork(base + '/me/default-bot', newDefault, { method: 'PUT' })
      if (session?.aborted) return
      open = false
      await onSaved?.()
    } catch (cause) {
      toast.error(String(cause))
    } finally {
      if (!session?.aborted) busy = false
    }
  }
  function submit() {
    if (previous.bot && defaultKey !== original && previous.pending_proxy_count > 0) confirm = true
    else void save()
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    class="sm:max-w-[540px]"
    onInteractOutside={(e) => {
      if (busy) e.preventDefault()
    }}
    onEscapeKeydown={(e) => {
      if (busy) e.preventDefault()
    }}
    showCloseButton={!busy}
  >
    <Dialog.Header>
      <Dialog.Title>我的 Bot</Dialog.Title><Dialog.Description>
        只影响你在 {team.name} 里的 Bot
      </Dialog.Description>
    </Dialog.Header>
    {#if error}<p role="alert">{error}</p>
    {:else if !ready}<p role="status">正在加载…</p>
    {:else}
      <fieldset disabled={busy} class="grid gap-2">
        <legend class="font-medium">拉入团队</legend>
        <p class="text-xs text-muted-foreground">团队成员可以看到并提及选中的 Bot。</p>
        {#each choices as c (key(c))}
          <label class="flex min-h-10 items-center gap-2">
            <Checkbox
              checked={selected.includes(key(c))}
              onCheckedChange={(checked) =>
                (selected = checked
                  ? [...selected, key(c)]
                  : selected.filter((id) => id !== key(c)))}
            />
            <BotAvatar shape={c.avatar_shape} color={c.avatar_color} class="size-7" />{c.name}
            <small class="ml-auto text-muted-foreground">
              {device(c.device_id)?.name ?? c.device_id}
            </small>
            <span
              class={[
                'size-1.5 rounded-full',
                device(c.device_id)?.state === 'online' ? 'bg-success' : 'bg-muted-foreground',
              ]}
              role="img"
              aria-label={device(c.device_id)?.state === 'online' ? '在线' : '离线'}
            ></span>
          </label>
        {:else}<p class="text-muted-foreground">没有可拉入的 Bot</p>{/each}
      </fieldset>
      <div class="grid gap-2">
        <span class="font-medium">
          我的默认 Bot <small class="text-muted-foreground">可选</small>
        </span>
        <Select.Root type="single" bind:value={defaultKey} disabled={busy}>
          <Select.Trigger class="w-full" aria-label="我的默认 Bot">
            {#if defaultChoice}<BotAvatar
                shape={defaultChoice.avatar_shape}
                color={defaultChoice.avatar_color}
                class="size-5"
              />{defaultChoice.name} · {device(defaultChoice.device_id)?.name ??
                defaultChoice.device_id}{:else}无{/if}
          </Select.Trigger>
          <Select.Content>
            <Select.Item value="none" label="无" />
            {#each choices as c (key(c))}<Select.Item value={key(c)} label={c.name}>
                <BotAvatar shape={c.avatar_shape} color={c.avatar_color} class="size-5" />{c.name} · {device(
                  c.device_id,
                )?.name ?? c.device_id}
              </Select.Item>{/each}
          </Select.Content>
        </Select.Root>
        <p class="flex gap-2 rounded-item bg-primary/10 p-3 text-xs text-primary">
          <EyeSlashIcon class="size-4 shrink-0" />藏在你的身份后，对他人不可见，别人 @你
          时自动由它代理。请求会先进入你的「团队消息」，由你确认后发给 Bot。选「无」时，别人 @你
          只会给你普通提醒。
        </p>
      </div>
    {/if}
    <Dialog.Footer>
      <Button variant="outline" disabled={busy} onclick={() => (open = false)}>取消</Button><Button
        disabled={busy || !ready}
        onclick={submit}
      >
        保存
      </Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
<AlertDialog.Root bind:open={confirm}>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>更改默认 Bot？</AlertDialog.Title><AlertDialog.Description>
        切换后，{previous.bot?.name} 尚未投递的 {previous.pending_proxy_count} 条请求会被关闭。
      </AlertDialog.Description>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel>取消</AlertDialog.Cancel><AlertDialog.Action onclick={save}>
        确认保存
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
