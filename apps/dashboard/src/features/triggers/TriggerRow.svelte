<script lang="ts">
  import { onMount } from 'svelte'
  import { toast } from 'svelte-sonner'
  import { t, currentLocale } from '$lib/i18n'
  import { statusLabel, botWorkStatusLabel } from '$lib/i18n/status'
  import { navigate } from '$lib/navigation'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { Switch } from '$lib/components/ui/switch'
  import { Button } from '$lib/components/ui/button'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { Badge } from '$lib/components/ui/badge'
  import { Progress } from '$lib/components/ui/progress'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import * as Alert from '$lib/components/ui/alert-dialog'
  import * as Dialog from '$lib/components/ui/dialog'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import SourceIcon from './SourceIcon.svelte'
  import MobileSwipeRow from '$lib/mobile/MobileSwipeRow.svelte'
  import * as Item from '$lib/components/ui/item'
  import Clock from 'phosphor-svelte/lib/ClockCounterClockwiseIcon'
  import GithubAppCard from './GithubAppCard.svelte'
  import type { GithubApp } from '../../api/triggers'
  import { githubSummary } from './model'
  import WebhookUrl from './WebhookUrl.svelte'
  import Stack from 'phosphor-svelte/lib/StackIcon'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { createBotList } from '../bots/botDirectory.svelte'
  import Warning from 'phosphor-svelte/lib/WarningCircleIcon'
  import More from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import Down from 'phosphor-svelte/lib/CaretDownIcon'
  import Send from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import Eye from 'phosphor-svelte/lib/EyeIcon'
  import Edit from 'phosphor-svelte/lib/PencilSimpleIcon'
  import Move from 'phosphor-svelte/lib/ArrowsLeftRightIcon'
  import Trash from 'phosphor-svelte/lib/TrashIcon'
  import { useDeviceRuntime } from '../../device/context'
  import type { Trigger, Preview } from '../../api/triggers'
  import {
    authLabel,
    destination,
    selected,
    sameTarget,
    broken,
    stateOf,
    restoredBotTarget,
    missingSigningSecret,
    pendingSecretLabel,
    clock,
    rule,
    date,
    duration,
    targetLabel,
  } from './model'
  import { refresh, sendTest } from './queries'
  import Meter from './Meter.svelte'
  import MobileAction from '../../shell/mobile/MobileAction.svelte'
  import History from './History.svelte'
  import TransferTarget from './TransferTarget.svelte'
  let {
    row,
    detail = false,
    created = false,
    apps,
  }: { apps?: GithubApp[]; row: Trigger; detail?: boolean; created?: boolean } = $props()
  const device = useDeviceRuntime()
  const mobile = $derived(isMobileShell())
  const stack = useMobileStack()
  const id = $derived(row.trigger_id)
  const feed = $derived(row.source_kind === 'rss' ? row.source_config : null)
  const watch = $derived(row.source_kind === 'path_watch' ? row.source_config : null)
  const x = $derived(row.source_kind === 'x_stream' ? row.source_config : null)
  const gh = $derived(row.source_kind === 'github' ? row.source_config : null)
  const app = $derived(gh ? apps?.find((a) => a.app_record_id === gh?.app_id) : undefined)
  const basic = $derived(row.source_kind === 'webhook' && row.source_config.auth.mode === 'basic_auth' ? row.source_config.auth : null)
  const token = $derived(row.source_kind === 'webhook' && row.source_config.auth.mode === 'header_token' ? row.source_config.auth : null)
  const hook = $derived(
    row.source_kind === 'webhook'
      ? { name: 'Webhook', auth: authLabel(row.source_config.auth.mode, $t), secret: row.source_config.auth.secret_name }
      : row.source_kind === 'stripe'
        ? { name: 'Stripe', auth: 'Stripe-Signature', secret: row.source_config.secret_name }
      : row.source_kind === 'linear'
        ? { name: 'Linear', auth: 'HMAC-SHA256', secret: row.source_config.secret_name }
      : row.source_kind === 'paddle'
        ? { name: 'Paddle', auth: 'HMAC-SHA256', secret: row.source_config.secret_name }
      : row.source_kind === 'shopify'
        ? { name: 'Shopify', auth: 'HMAC-SHA256', secret: row.source_config.secret_name }
      : row.source_kind === 'sentry'
        ? { name: 'Sentry', auth: 'HMAC-SHA256', secret: row.source_config.secret_name }
        : null,
  )
  const missingSecret = $derived(missingSigningSecret(row))
  const c = $derived(row.source_kind === 'system_load' ? row.source_config : null)
  const active = $derived(c ? selected(c) : [])
  const isBot = $derived(row.delivery_target_kind === 'bot')
  const bots = createBotList(device, () => isBot && (!broken(row) || row.disabled_reason === 'bot_archived'))
  const bot = $derived(bots.data?.find((b) => b.bot_id === row.delivery_target_id))
  const restored = $derived(restoredBotTarget(row, bots.data))
  const invalid = $derived(broken(row) && !restored)
  const topic = $derived(isBot && row.delivery_topic_id ? row.topic_title || row.delivery_topic_id : null)
  const target = $derived(targetLabel(row, $t))
  const disconnected = $derived(!!gh && !!apps && !app)
  const reason = $derived(
    disconnected
      ? $t('github.disconnected')
      : !restored && row.disabled_reason && row.disabled_reason !== 'manual'
        ? $t(`trigger.${row.disabled_reason}`)
        : '',
  )
  const sustain = $derived(c ? duration(c.sustain_sec, $t) : '')
  const cooldown = $derived(row.cooldown_sec ? duration(row.cooldown_sec, $t) : $t('trigger.none'))
  const poll = $derived(row.poll_interval_sec ? duration(row.poll_interval_sec, $t) : '')
  const received = $derived(row.webhook?.last_received_at ?? app?.webhook.last_received_at)
  let historySection = $state<HTMLDivElement>()
  onMount(() => {
    if (detail && new URLSearchParams(location.search).has('history')) historySection?.scrollIntoView()
  })
  let now = $state(Date.now())
  onMount(() => {
    const timer = setInterval(() => (now = Date.now()), 1000)
    return () => clearInterval(timer)
  })
  const status = $derived(restored ? 'disabled' : stateOf(row, now))
  const elapsed = $derived(Math.max(0, Math.floor((now - Date.parse(row.breach_since ?? '')) / 1000) || 0))
  const left = $derived(Math.ceil((Date.parse(row.cooldown_until ?? '') - now) / 1000))
  const warning = $derived(status === 'alerting' || status === 'pending')
  const label = $derived(
    status === 'disabled'
      ? missingSecret ? pendingSecretLabel(row, $t) : $t('schedule.disabled')
      : $t(`trigger.${status}`, {
          elapsed: clock(elapsed),
          total: clock(c?.sustain_sec ?? 0),
          time: date(status === 'alerting' ? row.alerted_at : row.cooldown_until, $currentLocale, true),
        }),
  )
  const targetState = $derived(
    typeof row.target_state === 'object' && row.target_state
      ? row.target_state.kind === 'idle'
        ? $t('state.idle')
        : botWorkStatusLabel(row.target_state, $t)
      : statusLabel(row.target_state ?? '—', $t),
  )
  const summary = $derived(
    feed ? [
      [$t('trigger.source'), $t('trigger.feed')],
      [$t('trigger.feedUrl'), feed.url],
      [$t('trigger.feedKeyword'), feed.keyword || '—'],
      [$t('trigger.poll'), poll],
      [$t('trigger.cooldown'), cooldown],
      [$t('schedule.deliver'), target],
      [$t('trigger.last'), date(row.last_triggered_at, $currentLocale)],
    ] : watch ? [
      [$t('trigger.source'), $t('trigger.pathWatch')],
      [$t('trigger.path'), watch.path],
      [$t('trigger.filename'), watch.filename || '—'],
      [$t('trigger.extension'), watch.extension || '—'],
      [$t('trigger.poll'), poll],
      [$t('trigger.cooldown'), cooldown],
      [$t('schedule.deliver'), target],
      [$t('trigger.last'), date(row.last_triggered_at, $currentLocale)],
    ] : gh || x
      ? [
          [$t('trigger.source'), gh ? $t('github.name') : 'X'],
          [$t('trigger.condition'), gh ? githubSummary(gh) : x!.rule],
          [$t('trigger.cooldown'), cooldown],
          [$t('schedule.deliver'), target],
          [$t('trigger.last'), date(row.last_triggered_at, $currentLocale)],
        ]
      : hook && row.webhook
        ? [
            [$t('trigger.source'), hook.name],
            [$t('hook.auth'), hook.auth],
            ...(basic ? [[$t('hook.basicUsername'), basic.username]] : []),
            ...(token ? [
              [$t('hook.tokenHeader'), token.header ?? 'X-Webhook-Token'],
              [$t('trigger.prefix'), token.prefix ? JSON.stringify(token.prefix) : '—'],
            ] : []),
            [$t('hook.secret'), hook.secret || '—'],
            [$t('trigger.cooldown'), cooldown],
            [$t('schedule.deliver'), target + ' (' + (reason || targetState) + ')'],
            [$t('hook.received'), date(row.webhook.last_received_at, $currentLocale)],
            [$t('trigger.last'), date(row.last_triggered_at, $currentLocale)],
          ]
        : c
          ? [
              [$t('trigger.source'), $t('trigger.load')],
              [$t('trigger.condition'), rule(c, $t)],
              [$t('trigger.sustain'), sustain],
              [$t('trigger.cooldown'), cooldown],
              [$t('schedule.deliver'), target + ' (' + (reason || targetState) + ')'],
              [$t('trigger.poll'), poll],
              [$t('trigger.recovery'), $t(c.notify_on_recovery ? 'schedule.enabled' : 'schedule.disabled')],
              [$t('trigger.last'), date(row.last_triggered_at, $currentLocale)],
            ]
          : [],
  )
  let dialog = $state<'transfer' | 'delete' | 'preview' | 'test' | 'more'>()
  let preview = $state<Preview>()
  let next = $state(destination())
  let enable = $state(true)
  let busy = $state(false)
  let sending = $state(false)
  let error = $state<string>()
  let highlight = $state<string>()
  const edit = () => navigate('/triggers', { id, edit: '' })
  function close() {
    dialog = undefined
    error = undefined
  }
  function afterSheet(fn: () => void) {
    if (stack && dialog) stack.back(fn)
    else {
      close()
      fn()
    }
  }
  function transfer() {
    next = destination()
    enable = !missingSecret
    dialog = 'transfer'
  }
  async function run(action: 'delete' | 'transfer' | 'toggle' | 'preview' | 'send') {
    if (busy) return
    busy = true
    error = undefined
    try {
      if (action === 'preview') {
        preview = (await device.api.previewTrigger(id)).preview
        dialog = 'preview'
        return
      }
      if (action === 'send') {
        sending = true
        highlight = await sendTest(device, row)
        close()
        return
      }
      if (action === 'toggle') await device.api.setTriggerEnabled(id, !row.enabled)
      if (action === 'transfer') {
        const moved = await device.api.transferTrigger(id, { ...next, enable })
        toast.success(
          $t('trigger.moved', { target: targetLabel(moved, $t) }) +
            ' · ' +
            $t(moved.enabled ? 'schedule.enabled' : 'schedule.disabled'),
        )
        close()
      }
      if (action === 'delete') {
        await device.api.deleteTrigger(id)
        afterSheet(() => {
          if (detail) void navigate('/triggers', undefined, { replaceState: true })
        })
      }
      await refresh(device)
    } catch (e) {
      error = String(e)
    } finally {
      busy = false
      sending = false
    }
  }
  const attention = $derived(invalid || warning)
</script>

{#snippet badge()}
  <Badge
    variant={attention
      ? 'warning'
      : status === 'error'
        ? 'destructive'
        : status === 'ok'
          ? 'success'
          : 'secondary'}
    class={status === 'cooling' ? 'bg-selected text-primary' : ''}
  >
    {invalid ? 'ⓘ' : '●'}
    {label}
  </Badge>
{/snippet}
{#snippet destinationLabel()}
  <span
    class={[
      'inline-flex max-w-full items-center gap-1 text-13',
      invalid ? 'text-warning-foreground' : 'text-muted-foreground',
    ]}
  >
    {#if invalid}
      <Warning class="shrink-0" />
    {:else if !isBot}
      <Stack class="shrink-0" />
    {:else if bot}
      <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-4" />
    {/if}
    <span class="truncate">{row.target_name || row.delivery_target_id}{topic ? ' #' + topic : ''}{reason ? ' · ' + reason : ''}</span>
  </span>
{/snippet}
{#snippet toggle()}
  <span class="relative flex h-11 items-center gap-2 px-2" title={invalid ? $t('trigger.brokenBody') : ''}>
    {#if detail}{$t('schedule.enable')}{/if}
    <Switch
      class={mobile ? 'ml-1 scale-125' : ''}
      aria-label={$t(row.enabled ? 'schedule.disable' : 'schedule.enable') + ' ' + row.name}
      disabled={invalid || missingSecret || busy}
      bind:checked={() => row.enabled, () => void run('toggle')}
    />
  </span>
{/snippet}
{#snippet menu()}
  <Menu.Root>
    <Menu.Trigger
      aria-label={$t('bots.moreActions')}
      class="relative grid size-8 place-items-center rounded-full hover:bg-muted"
    >
      <More size={18} />
    </Menu.Trigger>
    <Menu.Content align="end" class="w-max">
      {#if !detail}
        <Menu.Item onSelect={edit}>
          <Edit />{$t('common.edit')}
        </Menu.Item>
        <Menu.Item disabled={invalid || busy} onSelect={() => run('send')}>
          <Send />{$t('trigger.send')}
        </Menu.Item>
        <Menu.Item disabled={busy} onSelect={() => run('preview')}><Eye />{$t('trigger.preview')}</Menu.Item>
        <Menu.Item onSelect={() => navigate('/triggers', { id, history: '' })}>
          <Clock />{$t('trigger.history')}
        </Menu.Item>{/if}
      <Menu.Item onSelect={transfer}><Move />{$t('trigger.transfer')}…</Menu.Item>
      <Menu.Separator /><Menu.Item variant="destructive" onSelect={() => (dialog = 'delete')}>
        <Trash />{$t('trigger.delete')}…
      </Menu.Item>
    </Menu.Content>
  </Menu.Root>
{/snippet}
{#snippet testTitle()}{sending ? $t('trigger.sending') : $t('trigger.test')}<Down />{/snippet}
{#snippet mobileOption(send: boolean)}
  {#if send}<Send />{:else}<Eye />{/if}
  <span class="grid gap-1 text-left">
    {$t(send ? 'trigger.send' : 'trigger.preview')}<small class="text-muted-foreground">
      {$t(
        watch || feed ? (send ? 'trigger.pathTest' : 'trigger.pathPreview') : gh || hook
          ? send
            ? 'hook.test'
            : 'hook.preview'
          : send
            ? 'trigger.testHint'
            : 'trigger.previewHint',
        {
          target,
        },
      )}
    </small>
  </span>
{/snippet}
{#snippet condition()}
  {#if feed}
    {$t('trigger.feed')} · {feed.url}
  {:else if watch}
    {$t('trigger.pathWatch')} · {watch.path}
  {:else if x}
    X · {x.rule}
  {:else if gh}
    {$t('github.name')} · {githubSummary(gh)}
  {:else if hook}
    {hook.name} · {hook.auth}
  {:else if c}
    {rule(c, $t)} · {sustain} · {$t('trigger.cooldown')} {cooldown}
  {/if}
{/snippet}
{#snippet listRow()}
  {@const waiting = status === 'ok' && !!(row.webhook || app) && !received}
  <Item.Root class={['relative min-h-14 flex-nowrap px-0 py-2.5 hover:bg-muted/50', created && 'bg-selected']}>
    <SourceIcon kind={row.source_kind} />
    <Item.Content class="min-w-0 gap-1">
      <button
        class="truncate text-left font-medium after:absolute after:inset-0"
        onclick={() => navigate('/triggers', { id })}
      >
        {row.name}
      </button>
      <p class="truncate font-mono text-xs text-muted-foreground">
        {#if gh}{githubSummary(gh)}{:else}{@render condition()}{/if}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <span
          class={[
            'inline-flex items-center gap-1 text-xs',
            invalid
              ? 'text-destructive'
              : waiting
                ? 'text-muted-foreground'
                : warning
                  ? 'font-medium text-warning-foreground'
                  : status === 'error'
                    ? 'text-destructive'
                    : status === 'ok'
                      ? 'text-success'
                      : status === 'cooling'
                        ? 'text-primary'
                        : 'text-muted-foreground',
          ]}
        >
          <span class="size-1.5 rounded-full bg-current"></span>{waiting
            ? $t('trigger.waiting')
            : status === 'ok' && received
              ? $t('hook.received') + ' ' + date(received, $currentLocale)
              : label}
        </span>
        {@render destinationLabel()}
        <small class="text-muted-foreground">
          {row.last_triggered_at
            ? $t('trigger.last') + ' ' + date(row.last_triggered_at, $currentLocale)
            : $t('trigger.never')}
        </small>
      </div>
    </Item.Content>
    <Item.Actions class="relative gap-1">
      {@render toggle()}{@render menu()}
    </Item.Actions>
  </Item.Root>
{/snippet}
{#if !detail}
  {#if mobile}
    <MobileSwipeRow width={88} onhold={() => (dialog = 'delete')}>
      {#snippet actions()}<button
          class="flex-1 bg-destructive text-destructive-foreground"
          disabled={busy}
          onclick={() => (dialog = 'delete')}
        >
          {$t('common.delete')}
        </button>{/snippet}
      {@render listRow()}
    </MobileSwipeRow>
  {:else}{@render listRow()}{/if}
{:else}
  {#if mobile}<MobileAction label={$t('bots.moreActions')} detail onclick={() => (dialog = 'more')} />{:else}<button
      class="mb-2 text-muted-foreground"
      onclick={() => navigate('/triggers')}
    >
      ← {$t('trigger.title')}
    </button>{/if}
  <header class="flex flex-wrap items-center gap-2 bg-surface py-2 md:sticky md:top-0 md:z-10">
    <div class="flex min-w-0 flex-1 flex-wrap items-center gap-2 max-md:basis-full">
      <h1 class="w-full text-[22px] font-semibold wrap-anywhere md:w-auto md:text-2xl">{row.name}</h1>
      {@render badge()}
    </div>
    {#if mobile}<Button
        variant="outline"
        class="h-11 flex-1"
        disabled={busy}
        onclick={() => (dialog = 'test')}
      >
        {@render testTitle()}
      </Button>
    {:else}
      <Button variant="outline" size="sm" onclick={edit}><Edit />{$t('common.edit')}</Button>
      <Menu.Root>
        <Menu.Trigger disabled={busy} class="flex h-8 items-center gap-2 rounded-action border bg-card px-3">
          {@render testTitle()}
        </Menu.Trigger>
        <Menu.Content class="w-max whitespace-nowrap">
          <Menu.Item onSelect={() => run('preview')}><Eye />{$t('trigger.preview')}</Menu.Item>
          <Menu.Item disabled={invalid} onSelect={() => run('send')}><Send />{$t('trigger.send')}</Menu.Item>
        </Menu.Content>
      </Menu.Root>
    {/if}
    {@render toggle()}{#if !mobile}{@render menu()}{/if}
  </header>
  <div class="border-b pb-5 flex flex-wrap items-center gap-2 text-13 text-muted-foreground">
    <span class="inline-flex min-w-0 items-start gap-1">
      <SourceIcon kind={row.source_kind} />
      <span class="wrap-anywhere">
        {#if c}{$t('trigger.load')} ·
        {/if}{@render condition()}
      </span>
    </span><span class="hidden md:inline">→</span>
    {@render destinationLabel()}
  </div>
  {#if invalid && !disconnected}<div
      class="mt-5 flex flex-wrap items-center justify-between gap-2 rounded-item bg-warning/10 p-3 text-warning-foreground"
    >
      {reason} · {$t('trigger.brokenBody')}<Button variant="outline" onclick={transfer}>
        {$t('trigger.transfer')}
      </Button>
    </div>{/if}
  <div class="mt-8 mb-3 flex flex-wrap items-center justify-between gap-2 md:mt-10">
    <h2 class="text-base font-semibold">{$t('trigger.status')}</h2>
    {#if c || watch || feed}
      <p class="text-xs text-muted-foreground">
        {$t('trigger.every', { time: poll })} · {$t('trigger.updated', {
          time: date(row.last_checked_at, $currentLocale),
        })}
      </p>{/if}
  </div>
  <div class="mb-8 space-y-4 md:mb-10">
    <div class="flex flex-wrap items-center gap-3">
      <SourceIcon kind={row.source_kind} /><strong>
        {status === 'disabled' && !missingSecret ? $t('trigger.disabled') : label}
      </strong>
      {#if status === 'pending' || status === 'cooling'}
        <Progress
          value={Math.min(
            100,
            100 * (status === 'pending' && c ? elapsed / c.sustain_sec : 1 - left / row.cooldown_sec),
          )}
          class={['h-2 min-w-20 max-w-[360px] flex-1', warning && '[&>div]:bg-warning']}
        />
        <small>{status === 'pending' ? sustain : $t('trigger.remaining', { time: clock(left) })}</small>
      {:else if status === 'error'}<span class="text-destructive">
          {row.last_error} ×{row.consecutive_errors}
        </span>
      {:else if status === 'alerting' && c?.notify_on_recovery}{$t('trigger.recoverHint')}
      {:else if status === 'ok' && c}{rule(c, $t)} · {sustain}{/if}
    </div>
    <div class="space-y-3 border-t border-border/70 pt-4">
      {#if app}{#key app.app_record_id}<GithubAppCard {app} />{/key}{:else if gh && apps}<p>
          {$t('github.missing')}
        </p>{:else if row.webhook}<WebhookUrl {id} info={row.webhook} />{:else if c}
        {#if active.length > 1}<small>{$t(`trigger.${c.match_mode}`)}</small>{/if}
        <div class="grid gap-5 md:grid-flow-col md:auto-cols-fr">
          {#each active as metric}<Meter
              large
              {metric}
              limit={c[metric]}
              path={c.disk_path}
              sample={row.last_sample}
              disabled={!row.enabled}
            />{/each}
        </div>
      {/if}
    </div>
  </div>
  <h2 class="mb-3 text-base font-semibold">{$t('schedule.summary')}</h2>
  <dl class="mb-8 grid grid-cols-2 gap-4 text-13 md:mb-10 md:grid-cols-4">
    {#each summary as [key, value]}<div>
        <dt class="mb-1 text-xs text-muted-foreground">{key}</dt>
        <dd class="wrap-anywhere" class:text-warning={invalid && key === $t('schedule.deliver')}>{value}</dd>
      </div>{/each}
    {#if row.action_config.note}<div class="col-span-full border-l-2 pl-3 whitespace-pre-wrap wrap-anywhere">
        {row.action_config.note}
      </div>{/if}
  </dl>
  <div bind:this={historySection}><History {row} {highlight} /></div>
{/if}
{#if error}<ErrorToast message={error} />{/if}
{#if dialog === 'delete' && !mobile}
  <Alert.Root
    open
    onOpenChange={(open) => {
      if (!open) close()
    }}
  >
    <Alert.Content>
      <Alert.Title>{$t('trigger.delete')}</Alert.Title>
      <blockquote class="border-l-2 pl-3 wrap-anywhere">{row.name}</blockquote>
      <Alert.Description>{$t('trigger.deleteConfirm')}</Alert.Description>
      <Alert.Footer>
        <Alert.Cancel>{$t('common.cancel')}</Alert.Cancel><Button
          variant="destructive"
          disabled={busy}
          onclick={() => run('delete')}
        >
          {$t('common.delete')}
        </Button>
      </Alert.Footer>
    </Alert.Content>
  </Alert.Root>
{:else if dialog}
  <Dialog.Root
    open
    onOpenChange={(open) => {
      if (!open) close()
    }}
  >
    <ResponsiveDialog
      mode="sheet"
      dismiss={close}
      class={dialog === 'preview' ? 'sm:max-w-2xl' : 'sm:max-w-md'}
    >
      <Dialog.Title>{dialog === 'more' ? row.name : $t(`trigger.${dialog}`)}</Dialog.Title>
      <div class="grid min-w-0 gap-3 py-3 text-sm">
        {#if dialog === 'test'}
          {#each [false, true] as send}<button
              class="flex min-h-12 items-center gap-3 disabled:opacity-50"
              disabled={send && invalid}
              onclick={() => afterSheet(() => run(send ? 'send' : 'preview'))}
            >
              {@render mobileOption(send)}
            </button>{/each}
        {:else if dialog === 'more'}
          <Button class="h-11 justify-start" variant="ghost" onclick={() => afterSheet(edit)}>
            <Edit />{$t('common.edit')}
          </Button>
          <Button class="h-11 justify-start" variant="ghost" onclick={() => afterSheet(transfer)}>
            <Move />{$t('trigger.transfer')}
          </Button>
          <Button
            class="h-11 justify-start text-destructive"
            variant="ghost"
            onclick={() => afterSheet(() => (dialog = 'delete'))}
          >
            <Trash />{$t('trigger.delete')}
          </Button>
        {:else if dialog === 'preview' && preview}
          {#if !hook && !watch && !feed}
            <p
              class={[
                'rounded-item p-3',
                preview.evaluation.matched ? 'bg-warning/10 text-warning-foreground' : 'bg-muted',
              ]}
            >
              {$t(preview.evaluation.matched ? 'trigger.yes' : 'trigger.no')}
            </p>
          {/if}
          <pre
            class="max-h-[50vh] overflow-auto rounded-item border bg-surface p-3 text-xs whitespace-pre-wrap wrap-anywhere">{preview.message}</pre>
          <Dialog.Footer>
            <Button variant="outline" onclick={close}>{$t('common.close')}</Button><Button
              disabled={invalid || busy || !!preview.invalid_reason}
              onclick={() => run('send')}
            >
              <Send />{$t(sending ? 'trigger.sending' : 'trigger.send')}
            </Button>
          </Dialog.Footer>
        {:else if dialog === 'transfer'}
          <Dialog.Description>{$t('trigger.transferHint')}</Dialog.Description>
          <TransferTarget bind:target={next} />
          {#if !row.enabled && !missingSecret}<label class="flex items-center gap-2">
              <Checkbox bind:checked={enable} />{$t('trigger.enableAfter')}
            </label>{/if}
          <Button
            class="max-md:h-11"
            disabled={busy || !next.delivery_target_id || sameTarget(row, next)}
            onclick={() => run('transfer')}
          >
            {$t('trigger.transfer')}
          </Button>
        {:else}
          <blockquote class="border-l-2 pl-3 wrap-anywhere">{row.name}</blockquote>
          <Dialog.Description>{$t('trigger.deleteConfirm')}</Dialog.Description>
          <Dialog.Footer>
            <Button variant="outline" onclick={close}>{$t('common.cancel')}</Button><Button
              variant="destructive"
              disabled={busy}
              onclick={() => run('delete')}
            >
              {$t('common.delete')}
            </Button>
          </Dialog.Footer>
        {/if}
      </div>
    </ResponsiveDialog>
  </Dialog.Root>
{/if}
