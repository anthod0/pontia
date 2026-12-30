<script lang="ts">
  import Clock from 'phosphor-svelte/lib/ClockCountdownIcon'
  import Tree from 'phosphor-svelte/lib/TreeStructureIcon'
  import Arrow from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import Info from 'phosphor-svelte/lib/InfoIcon'
  import { Switch } from '$lib/components/ui/switch'
  import { showErrorToast } from '$lib/errorToast'
  import { dashboardPath } from '$lib/navigation'
  import { currentLocale, t } from '$lib/i18n'
  import type { Schedule } from '../../api/types'
  import type { Trigger } from '../../api/triggers'
  import { useDeviceRuntime } from '../../device/context'
  import { cadence, runPath, runStatus, scheduleTitle, slot } from '../schedules/format'
  import { createBotList } from '../bots/botDirectory.svelte'
  import { authLabel, restoredBotTarget, broken, clock, date, githubSummary, missingSigningSecret, pendingSecretLabel, rule, stateOf } from '../triggers/model'
  import SourceIcon from '../triggers/SourceIcon.svelte'

  let {
    row,
    other,
    now,
    mobile,
    online,
    open,
    botId,
    topicId,
  }: {
    row: Schedule | Trigger
    other: boolean
    now: number
    mobile: boolean
    online: boolean
    open: (id: string) => void
    botId: string
    topicId: string | null
  } = $props()
  const device = useDeviceRuntime()
  const task = $derived('schedule_id' in row ? row : null)
  const event = $derived('trigger_id' in row ? row : null)
  const name = $derived('schedule_id' in row ? scheduleTitle(row) : row.name)
  const kind = $derived(task ? 'schedules' : 'triggers')
  const id = $derived('schedule_id' in row ? row.schedule_id : row.trigger_id)
  const href = $derived(dashboardPath('/' + kind) + '?id=' + encodeURIComponent(id))
  const archived = $derived(row.topic_status === 'archived' || event?.disabled_reason === 'topic_archived')
  const bots = createBotList(device, () => event?.disabled_reason === 'bot_archived')
  const restored = $derived(event && restoredBotTarget(event, bots.data))
  const invalid = $derived(archived || (event ? broken(event) && !restored : !!task?.delivery_topic_id && task.topic_status !== 'open'))
  const run = $derived(task?.last_run)
  const running = $derived(run?.status === 'running')
  const path = $derived(task && running && run?.workflow_id ? runPath(task, run) : null)
  const missingSecret = $derived(!!event && missingSigningSecret(event))
  const eventState = $derived(restored ? 'disabled' : event ? stateOf(event, now) : null)
  const warning = $derived(eventState === 'pending' || eventState === 'alerting')
  const status = $derived(
    !event || !eventState
      ? ''
      : eventState === 'disabled'
        ? missingSecret ? pendingSecretLabel(event, $t) : $t('schedule.disabled')
        : $t(`trigger.${eventState}`, {
            elapsed: clock(Math.max(0, Math.floor((now - Date.parse(event.breach_since ?? '')) / 1000) || 0)),
            total: clock(event.source_kind === 'system_load' ? event.source_config.sustain_sec : 0),
            time: date(eventState === 'alerting' ? event.alerted_at : event.cooldown_until, $currentLocale, true),
          }),
  )
  const summary = $derived.by(() => {
    if (task)
      return [
        running && run && runStatus(run, $t),
        task.workflow && task.workflow.nodes.length + ' ' + $t('workflows.nodes'),
        cadence(task.cron_expr, $currentLocale, $t),
        task.enabled
          ? $t('schedule.next') + ' ' + slot(task.next_run_at, task.device_timezone, $currentLocale)
          : $t('schedule.noAuto'),
      ]
        .filter(Boolean)
        .join(' · ')
    if (!event) return ''
    switch (event.source_kind) {
      case 'github':
        return githubSummary(event.source_config)
      case 'system_load':
        return rule(event.source_config, $t)
      case 'rss':
        return event.source_config.url
      case 'path_watch':
        return event.source_config.path
      case 'x_stream':
        return event.source_config.rule
      case 'webhook':
        return authLabel(event.source_config.auth.mode, $t)
      case 'stripe':
        return 'Stripe'
      case 'linear':
        return 'Linear'
      case 'shopify':
        return 'Shopify'
      case 'sentry':
        return 'Sentry'
      case 'paddle':
        return 'Paddle'
    }
  })

  let pending = $state<boolean | null>(null)
  let failure = $state('')
  async function toggle(value: boolean) {
    if (!online || invalid || missingSecret || pending !== null || value === row.enabled) return
    pending = value
    failure = ''
    try {
      if (task) await device.api.setScheduleEnabled(id, value)
      else await device.api.setTriggerEnabled(id, value)
      await device.queryClient.invalidateQueries({ queryKey: [device.id, kind] })
    } catch (error) {
      const message = $t('automation.toggle', {
        action: $t(value ? 'schedule.enable' : 'schedule.disable'),
        error: error instanceof Error ? error.message : String(error),
      })
      if (mobile) showErrorToast(message, { action: { label: $t('common.retry'), onClick: () => toggle(value) } })
      else failure = message
    } finally {
      pending = null
    }
  }
</script>

<div class="automation-row group">
  <span
    class={[
      'mt-0.5 grid size-4 place-items-center [&>*]:size-4',
      warning
        ? 'text-warning'
        : event && ['github', 'sentry', 'x_stream'].includes(event.source_kind)
          ? 'text-heading'
          : 'text-muted-foreground',
    ]}
  >
    {#if event}<SourceIcon small kind={event.source_kind} />{:else if task?.workflow}<Tree />{:else}<Clock />{/if}
  </span>
  <div class="min-w-0">
    <div class="flex items-center gap-1">
      <a
        {href}
        class="truncate font-medium text-heading after:absolute after:inset-0"
        aria-label={$t('automation.open', { name })}
        title={name}
      >
        {name}
      </a>
      <Arrow class="invisible size-3 shrink-0 group-hover:visible" />
      {#if other}<span
          class="ml-auto max-w-2/5 truncate text-xs"
          class:line-through={archived}
          class:text-warning={archived}
        >
          {row.delivery_topic_id ? '# ' + (row.topic_title ?? row.delivery_topic_id) : $t('schedule.mainChat')}
        </span>{/if}
    </div>
    <div class="automation-meta truncate" title={[status, summary].filter(Boolean).join(' · ')}>
      {#if event}<span
          class={warning || invalid
            ? 'text-warning'
            : eventState === 'error'
              ? 'text-destructive'
              : eventState === 'ok'
                ? 'text-success'
                : eventState === 'cooling'
                  ? 'text-primary'
                  : ''}
        >
          <span class="inline-block size-1.5 rounded-full bg-current align-middle"></span>
          {status}
        </span>{' · '}{:else if running}<span class="text-busy">● </span>{/if}{summary}
    </div>
  </div>
  <div class="relative z-10 grid place-items-center self-center" class:size-11={mobile}>
    <Switch
      size={mobile ? 'default' : 'sm'}
      class={mobile ? 'scale-[1.38] after:inset-x-0!' : ''}
      bind:checked={() => pending ?? row.enabled, toggle}
      disabled={!online || invalid || missingSecret || pending !== null}
      aria-label={$t(row.enabled ? 'schedule.disable' : 'schedule.enable') + ' ' + name}
    />
  </div>
  <div class="automation-meta col-span-2 col-start-2 empty:hidden [&_a]:relative [&_a]:text-primary [&_a:hover]:underline">
    {#if failure}<div role="alert" class="text-destructive">
        <Info class="inline size-3.5" />
        {failure}
        <button disabled={!online} class="relative text-primary" onclick={() => toggle(!row.enabled)}>
          {$t('common.retry')}
        </button>
      </div>
    {:else if invalid}<span class="text-warning">
        <Info class="inline size-3.5" />
        {$t(archived ? 'automation.archived' : event?.disabled_reason === 'bot_archived' ? 'trigger.bot_archived' : event ? 'trigger.broken' : 'schedule.deletedTarget')}
      </span> <a {href}>{$t('automation.transfer')}</a>
    {:else if run?.status === 'failed'}<span class="text-destructive">
        <Info class="inline size-3.5" />
        {$t('automation.lastFailed')}{run.failure?.summary ? ' · ' + run.failure.summary : ''}
      </span> <a {href}>{$t('automation.history')}</a>
    {:else if event && eventState === 'error'}<span class="text-destructive" title={event.last_error ?? ''}>
        <Info class="inline size-3.5" />
        {$t('automation.readError', { n: event.consecutive_errors })}
      </span> <a {href}>{$t('automation.view')}</a>
    {:else if path && run?.workflow_id}
      <a
        href={dashboardPath(path)}
        onclick={(e) => {
          const dest = run?.workflow_bot_destination
          if (
            run?.workflow_id &&
            (dest ? dest.bot_id === botId && dest.topic_id === topicId : !other) &&
            !e.metaKey &&
            !e.ctrlKey
          ) {
            e.preventDefault()
            open(run.workflow_id)
          }
        }}
      >
        {$t('automation.openRun')} ›
      </a>
    {/if}
  </div>
</div>
