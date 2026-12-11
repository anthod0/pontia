<script lang="ts">
  import { showCoworkError } from './errorToast'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import type { BotChoice } from './api'
  import { Label } from '$lib/components/ui/label'
  import * as Item from '$lib/components/ui/item'
  import { untrack } from 'svelte'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { errorAlert } from './CoworkPresentation.svelte'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { Button } from '$lib/components/ui/button'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { useDashboardHost } from '../../device/hostContext'
  import type { Bot } from '../../api/types'
  import { useCowork } from './context'
  import type { DefaultBot, Team } from './types'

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
  const key = (bot: Pick<BotChoice, 'device_id' | 'local_bot_id'>) => bot.device_id + '/' + bot.local_bot_id
  const device = (id: string) => host.devices.find((d) => d.id === id)
  let loadedChoices = $state<BotChoice[]>([])
  const choices = $derived(loadedChoices.filter(choice => {
    const target = device(choice.device_id)
    return !target || target.coworkEnabled
  }))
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
        access.api.members(base, signal),
        access.api.defaultBot(base, signal),
        Promise.all(
          host.devices.filter((d) => d.coworkEnabled).map(async (d) => {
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
      loadedChoices = [...available.values()].sort(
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
      base = team.id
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
    const base = team.id,
      session = lifetime,
      bindings = joined
    const included = new Set(selected)
    const newDefault = defaultKey === original ? undefined : defaultKey === 'none' ? { bot: null } : defaultChoice
    try {
      for (const choice of choices) {
        const id = key(choice)
        if (included.has(id) && !bindings[id]) {
          const added = await access.api.addBot(base, choice)
          bindings[id] = added.id
        } else if (!included.has(id) && bindings[id]) {
          await access.api.removeBot(base, bindings[id])
          delete bindings[id]
        }
      }
      if (newDefault !== undefined)
        await access.api.setDefaultBot(base, newDefault)
      if (session?.aborted) return
      open = false
      await onSaved?.()
    } catch (cause) {
      showCoworkError(cause)
    } finally {
      if (!session?.aborted) busy = false
    }
  }
  function submit() {
    if (previous.bot && defaultKey !== original && previous.pending_proxy_count > 0) confirm = true
    else void save()
  }
</script>

<Dialog.Root
  bind:open={
    () => open,
    (value) => {
      if (!busy) open = value
    }
  }
>
  <ResponsiveDialog
    mode="sheet"
    dismiss={() => {
      if (!busy) open = false
    }}
    showCloseButton={!busy}
    class="sm:max-w-[540px]"
  >
    <div class="grid gap-4">
      <Dialog.Header>
        <Dialog.Title>My Bots</Dialog.Title><Dialog.Description>
          These settings apply to your bots in {team.name}.
        </Dialog.Description>
      </Dialog.Header>
      {#if error}{@render errorAlert(error)}
      {:else if !ready}<div role="status" aria-label="Loading…" class="grid w-full gap-2"><Skeleton class="h-6 w-24" /><Skeleton class="h-4 w-2/3" /><div class="flex h-11 items-center gap-2"><Skeleton class="size-4" /><Skeleton class="size-7" /><Skeleton class="h-4 w-20" /></div><Skeleton class="mt-2 h-5 w-32" /><Skeleton class="h-9 w-full" /></div>
      {:else}
        <fieldset disabled={busy} class="grid gap-2">
          <legend class="font-medium">Add to team</legend>
          <p class="text-xs text-muted-foreground">Team members can see and mention the bots you select.</p>
          {#each choices as c (key(c))}
            <Item.Root size="sm" class="px-0">
              <Item.Media>
                <Checkbox
                  id={'bot-' + key(c)}
                  checked={selected.includes(key(c))}
                  onCheckedChange={(checked) =>
                    (selected = checked ? [...selected, key(c)] : selected.filter((id) => id !== key(c)))}
                />
              </Item.Media><Label class="min-w-0 flex-1" for={'bot-' + key(c)}>
                <BotAvatar shape={c.avatar_shape} color={c.avatar_color} class="size-7" />{c.name}
              </Label>
              <small class="ml-auto text-muted-foreground">
                {device(c.device_id)?.name ?? c.device_id}
              </small>
              <span
                class={[
                  'size-1.5 rounded-full',
                  device(c.device_id)?.state === 'online' ? 'bg-idle' : 'bg-inactive',
                ]}
                role="img"
                aria-label={device(c.device_id)?.state === 'online' ? 'Online' : 'Offline'}
              ></span>
            </Item.Root>
          {:else}<p class="text-sm text-muted-foreground">No bots available to add</p>{/each}
        </fieldset>
        <div class="grid gap-2">
          <Label for="default-team-bot">
            My default bot <small class="text-muted-foreground">Optional</small>
          </Label>
          <ResponsiveSelect
            id="default-team-bot"
            bind:value={defaultKey}
            options={[null, ...choices]}
            disabled={busy}
            label="My default bot"
            triggerClass="w-full"
            keyOf={(c) => (c ? key(c) : 'none')}
            labelOf={(c) => (c ? c.name + ' · ' + (device(c.device_id)?.name ?? c.device_id) : 'None')}
          >
            {#snippet trigger()}{@render botOption(defaultChoice)}{/snippet}
            {#snippet option(c)}{@render botOption(c)}{/snippet}
          </ResponsiveSelect>
        </div>
      {/if}
      <Dialog.Footer>
        <Button variant="outline" disabled={busy} onclick={() => (open = false)}>Cancel</Button><Button
          disabled={busy || !ready}
          onclick={submit}
        >
          Save
        </Button>
      </Dialog.Footer>
    </div>
  </ResponsiveDialog>
</Dialog.Root>
<AlertDialog.Root bind:open={confirm}>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>Change your default bot?</AlertDialog.Title><AlertDialog.Description>
        Changing your default bot will close {previous.pending_proxy_count} pending {previous.pending_proxy_count ===
        1
          ? 'request'
          : 'requests'} for {previous.bot?.name}.
      </AlertDialog.Description>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel>Cancel</AlertDialog.Cancel><AlertDialog.Action onclick={save}>
        Confirm changes
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>

{#snippet botOption(c: BotChoice | null | undefined)}
  {#if c}<BotAvatar shape={c.avatar_shape} color={c.avatar_color} class="size-5" />{c.name} · {device(
      c.device_id,
    )?.name ?? c.device_id}{:else}None{/if}
{/snippet}
