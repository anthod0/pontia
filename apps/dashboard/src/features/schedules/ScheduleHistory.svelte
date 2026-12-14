<script lang="ts">
  import { createQueries } from '@tanstack/svelte-query'
  import { t, currentLocale } from '$lib/i18n'
  import { dashboardPath } from '$lib/navigation'
  import FailureNotice from '$lib/components/FailureNotice.svelte'
  import type { Schedule, ScheduleRun } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { triggeringNode } from '../workflows/model'
  import { runPath, runStatus, slot } from './format'

  let { task, runs, manual }: { task: Schedule; runs: ScheduleRun[]; manual: ReadonlySet<string> } = $props()
  const device = useDeviceRuntime()
  const failedIds = $derived(runs.flatMap(run => run.status === 'failed' && run.workflow_id ? [run.workflow_id] : []))
  const failed = createQueries(() => ({
    queries: failedIds.map(id => ({
      queryKey: ['workflow', device.id, id],
      queryFn: ({ signal }: { signal: AbortSignal }) => device.api.getWorkflow(id, signal),
      select: triggeringNode,
    })),
  }), () => device.queryClient)
  const duration = $derived(new Intl.NumberFormat($currentLocale, { style: 'unit', unit: 'second', maximumFractionDigits: 1 }))
</script>

<div class="flex items-center justify-between gap-4">
  <h2 class="shrink-0 text-base font-semibold">{$t('schedule.history')}</h2>
  <small class="text-right text-xs text-muted-foreground">{$t('schedule.historyNote')}</small>
</div>
<div class="mt-4 overflow-x-auto">
  <table class="w-full min-w-[580px] text-left text-13 tabular-nums">
    <thead class="text-xs text-muted-foreground">
      <tr>
        {#each (['start', 'trigger', 'result', 'note', 'duration'] as const) as key}
          <th class="py-2 pr-3 font-normal">{$t(`schedule.${key}`)}</th>
        {/each}
        <th><span class="sr-only">{$t('schedule.openRun')}</span></th>
      </tr>
    </thead>
    <tbody>
      {#each runs as run (run.run_id)}
        {@const path = runPath(task, run)}
        {@const node = run.workflow_id && failed[failedIds.indexOf(run.workflow_id)]?.data}
        <tr class="border-t border-border/70">
          <td class="py-3 pr-3 whitespace-nowrap"><time datetime={run.created_at}>{slot(run.created_at, run.device_timezone, $currentLocale)}</time></td>
          <td class="pr-3 text-muted-foreground">{manual.has(run.run_id) ? $t('schedule.manual') : '—'}</td>
          <td class="pr-3" class:text-destructive={run.status === 'failed'} class:text-muted-foreground={run.status === 'skipped'}>
            <span class="inline-flex items-center gap-2">
              <span class="size-1.5 shrink-0 rounded-full border border-current" class:bg-current={run.status !== 'skipped'}></span>
              {runStatus(run, $t)}
            </span>
          </td>
          <td class="w-1/3 py-2 pr-3 text-muted-foreground wrap-anywhere">
            {#if node}<code class="rounded-action bg-muted px-2 py-0.5 text-xs">{node.id}</code> {node.title}
            {:else if run.skip_reason}{run.skip_reason === 'overlap_active' ? $t('schedule.overlap') : run.skip_reason}{/if}
            {#if run.failure}<FailureNotice failure={run.failure} sessionId={run.session_id} time={run.created_at} />{/if}
          </td>
          <td class="whitespace-nowrap text-muted-foreground">{run.duration_ms == null ? '—' : duration.format(run.duration_ms / 1000)}</td>
          <td class="pl-2 text-right text-xs whitespace-nowrap">{#if path}<a class="text-primary hover:underline" href={dashboardPath(path)}>{$t(run.workflow_id ? 'schedule.openWorkflow' : 'schedule.open')}</a>{/if}</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>
