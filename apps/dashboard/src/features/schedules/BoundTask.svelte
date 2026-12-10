<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { t, currentLocale } from '$lib/i18n'
  import { Switch } from '$lib/components/ui/switch'
  import type { Schedule, ScheduleRun } from '../../api/types'
  import { scheduleActions } from './queries'
  import { cadence, runStatus, scheduleTitle, slot } from './format'
  let { task, manage }: { task: Schedule; manage: () => void } = $props()
  let returned = $state<ScheduleRun | null>(null)
  const last = $derived(
    returned && (!task.last_run || returned.scheduled_for > task.last_run.scheduled_for)
      ? returned
      : task.last_run,
  )
  const action = scheduleActions(
    () => task.schedule_id,
    (run) => (returned = run),
  )
</script>

<section class="space-y-1 py-2 text-13">
  <div class="flex items-center gap-3">
    <strong class="min-w-0 flex-1 truncate text-sm">{scheduleTitle(task)}</strong>
    <Switch
      size="sm"
      bind:checked={() => task.enabled, (v) => action.mutate(v ? 'enable' : 'disable')}
      disabled={action.isPending}
      aria-label={$t(task.enabled ? 'schedule.disable' : 'schedule.enable')}
    />
  </div>
  <p class="text-muted-foreground" title={task.cron_expr}>
    {#if task.workflow}{task.workflow.nodes.length} {$t('workflows.nodes')} · {/if}{$t(`schedule.policy.${task.overlap_policy}`)} · {cadence(task.cron_expr, $currentLocale, $t)} · {task.enabled
      ? $t('schedule.next') + ' ' + slot(task.next_run_at, task.device_timezone, $currentLocale)
      : $t('schedule.disabled')}
  </p>
  <p class="text-muted-foreground">
    {$t('schedule.last')}
    {last
      ? slot(last.scheduled_for, last.device_timezone, $currentLocale) + ' · ' + runStatus(last, $t)
      : '—'}
  </p>
  <div class="flex justify-between text-primary">
    <button class="min-h-9 md:min-h-6" disabled={action.isPending} onclick={() => action.mutate('run')}>
      {$t('schedule.run')}
    </button>
    <button onclick={manage}>
      {$t('schedule.manage')}
    </button>
  </div>
  {#if action.error}<ErrorToast message={action.error.message} />{/if}
</section>
