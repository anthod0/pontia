<script lang="ts">
  import { t } from '$lib/i18n'
  import { IsMobile } from '$lib/hooks/is-mobile.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import * as Sheet from '$lib/components/ui/sheet'
  import * as Popover from '$lib/components/ui/popover'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import CaretDown from 'phosphor-svelte/lib/CaretDownIcon'
  import Robot from 'phosphor-svelte/lib/RobotIcon'
  import WarningCircle from 'phosphor-svelte/lib/WarningCircleIcon'
  import type { Destination, Trigger } from '../../api/triggers'
  import type { Bot, BotTopicSummary } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { createBotList } from '../bots/botDirectory.svelte'
  import { sameTarget } from './model'
  import TargetMenu from './TargetMenu.svelte'

  let {
    target = $bindable(),
    label = $bindable(''),
    row,
  }: { target: Destination; label?: string; row?: Trigger } = $props()
  const device = useDeviceRuntime()
  const bots = createBotList(device)
  const ordered = $derived(bots.data ? device.botOrder.sorted(bots.data) : [])
  const viewport = new IsMobile()
  const stack = useMobileStack()
  const mobile = $derived(!!stack || viewport.current)
  let open = $state(false)
  let drill = $state('')
  let button = $state<HTMLButtonElement | null>(null)
  let tabbing = false
  function tabOut() {
    tabbing = true
    button?.focus()
    open = false
  }
  function close() {
    if (drill && stack) stack.back(() => (open = false))
    else open = false
  }
  let picked = $state.raw<BotTopicSummary>()
  const id = $derived(target.delivery_target_id)
  const bot = $derived(ordered.find((b) => b.bot_id === id))
  const original = $derived(row && sameTarget(row, target) ? row : undefined)
  const session = $derived(!id && row?.delivery_target_kind === 'session')
  const archived = $derived(
    original?.disabled_reason === 'topic_archived' || original?.topic_status === 'archived',
  )
  const deleted = $derived(original?.disabled_reason === 'bot_deleted' || (!!id && bots.isSuccess && !bot))
  const warning = $derived(session ? 'replaceSession' : deleted ? 'replaceBot' : archived ? 'reselect' : null)
  const name = $derived(
    session
      ? $t('trigger.session') + ' ' + (row?.target_name || row?.delivery_target_id)
      : bot?.name || original?.target_name || id,
  )
  const topic = $derived(target.delivery_topic_id)
  const chat = $derived(topic ? picked?.title || original?.topic_title || topic : $t('schedule.mainChat'))
  const separator = $derived(topic ? '/' : '·')
  const text = $derived(
    name ? name + (session || deleted ? '' : ' ' + separator + ' ' + chat) : $t('trigger.chooseTarget'),
  )
  const trigger = $derived({
    'aria-label': $t('schedule.deliver') + ': ' + text,
    'aria-invalid': !!warning,
    class: [
      'flex w-full min-w-0 items-center gap-1.5 rounded-field border border-input pl-2.5 pr-2 text-sm leading-none outline-none hover:border-ring/60 focus-visible:ring-2 focus-visible:ring-ring/50 data-[state=open]:border-ring aria-invalid:border-warning/60',
      mobile ? 'min-h-11 gap-[7px] text-base' : 'h-8',
    ].join(' '),
  })
  $effect(() => {
    label = bot && !warning ? text : ''
  })
  function choose(b: Bot, topic?: BotTopicSummary) {
    picked = topic
    target.delivery_target_id = b.bot_id
    target.delivery_topic_id = topic?.id ?? null
    close()
  }
</script>

{#snippet value()}
  {#if !name}<span class="truncate text-muted-foreground">{text}</span>
  {:else}
    {#if bot}<BotAvatar
        shape={bot.avatar_shape}
        color={bot.avatar_color}
        class={mobile ? 'mr-0.5 size-[22px]' : 'mr-0.5 size-[18px]'}
      />
    {:else if deleted}<Robot size={18} />{/if}
    <span
      class={[
        'max-w-[min(50%,16em)] truncate font-medium leading-none text-heading',
        (session || deleted) && 'text-muted-foreground line-through',
      ]}
    >
      {name}
    </span>
    {#if !session && !deleted}
      <span class="relative -top-[0.06em] leading-none text-muted-foreground">{separator}</span>
      <span
        class={[
          'truncate leading-none',
          (!topic || archived) && 'text-muted-foreground',
          archived && 'line-through',
        ]}
      >
        {chat}
      </span>
    {/if}
    {#if archived || deleted}<span
        class="flex h-[18px] shrink-0 items-center gap-1 rounded-full bg-warning/14 px-1.5 text-xs text-warning"
      >
        <WarningCircle />{$t(original?.disabled_reason === 'bot_archived' && !bot ? 'trigger.bot_archived' : deleted ? 'trigger.bot_deleted' : 'trigger.archivedTag')}
      </span>{/if}
  {/if}
  <CaretDown class="ml-auto size-4 shrink-0 text-muted-foreground" />
{/snippet}
{#snippet menu()}
  <TargetMenu
    bots={ordered}
    loading={bots.isLoading}
    {mobile}
    {target}
    {choose}
    {tabOut}
    bind:expanded={drill}
  />
{/snippet}
{#if mobile}
  <Sheet.Root
    {open}
    onOpenChange={(next) => {
      if (next) open = true
      else close()
    }}
  >
    <Sheet.Trigger {...trigger}>{@render value()}</Sheet.Trigger>
    <BottomSheet
      dismiss={close}
      class="max-h-[85dvh] overflow-hidden"
      onOpenAutoFocus={(e) => e.preventDefault()}
    >
      {@render menu()}
    </BottomSheet>
  </Sheet.Root>
{:else}
  <Popover.Root bind:open onOpenChange={() => (drill = '')}>
    <Popover.Trigger bind:ref={button} {...trigger}>{@render value()}</Popover.Trigger>
    <Popover.Content
      trapFocus={false}
      onCloseAutoFocus={(event) => {
        if (tabbing) event.preventDefault()
        tabbing = false
      }}
      align="start"
      class="relative gap-0 p-1.5"
    >
      {@render menu()}
    </Popover.Content>
  </Popover.Root>
{/if}
<p class={['text-xs', warning ? 'text-warning' : 'text-muted-foreground']}>
  {$t(warning ? `trigger.${warning}` : 'trigger.botHint')}
</p>
{#if bots.error}<ErrorToast message={bots.error} />{/if}
