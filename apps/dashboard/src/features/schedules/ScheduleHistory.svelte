<script lang="ts">
  import { createQueries } from '@tanstack/svelte-query'
  import { t, currentLocale } from '$lib/i18n'
  import Arrow from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { dashboardPath, navigate } from '$lib/navigation'
  import FailureNotice from '$lib/components/FailureNotice.svelte'
  import type { Schedule, ScheduleRun } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { triggeringNode } from '../workflows/model'
  import { runPath, runStatus, slot } from './format'

  let { task, runs, manual }: { task: Schedule; runs: ScheduleRun[]; manual: ReadonlySet<string> } = $props()
  const mobile = $derived(isMobileShell())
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

<div class={mobile ? "space-y-1" : "flex items-center justify-between gap-4"}>
  <h2 class="shrink-0 text-base font-semibold">{$t('schedule.history')}</h2>
  <small class="text-right text-xs text-muted-foreground">{$t('schedule.historyNote')}</small>
</div>
{#snippet result(run: ScheduleRun)}
  <span class="inline-flex items-center gap-2">
    <span class="size-1.5 shrink-0 rounded-full border border-current" class:bg-current={run.status !== 'skipped'}></span>
    {runStatus(run, $t)}
  </span>
{/snippet}

{#if mobile}
  <div class="mt-3 divide-y divide-border/70 border-y border-border/70 tabular-nums">
    {#each runs as run (run.run_id)}
      {@const path = run.status !== 'skipped' && runPath(task, run)}
      {@const node = run.workflow_id && failed[failedIds.indexOf(run.workflow_id)]?.data}
      <div>
        <button class="flex min-h-[62px] w-full items-center gap-2 py-2 text-left" disabled={!path} onclick={() => path && navigate(path)}>
          <span class="min-w-0 flex-1">
            <time datetime={run.created_at}>{slot(run.created_at, run.device_timezone, $currentLocale)}</time>
            <span class="ml-1 text-xs text-muted-foreground">{manual.has(run.run_id) ? $t('schedule.manual') : '—'}</span>
            <span class="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
              <span class="flex" class:text-destructive={run.status === 'failed'} class:text-foreground={run.status !== 'failed' && run.status !== 'skipped'}>{@render result(run)}</span>
              {#if node}{$t('schedule.stoppedAt')} <code class="rounded-action bg-muted px-1.5 py-0.5 text-11">{node.id}</code>
              {:else if run.skip_reason}{run.skip_reason === 'overlap_active' ? $t('schedule.overlap') : run.skip_reason}{/if}
            </span>
          </span>
          {#if run.duration_ms != null}<span class="text-xs text-muted-foreground">{duration.format(run.duration_ms / 1000)}</span>{/if}
          {#if path}<Arrow class="size-4 text-primary" />{/if}
        </button>
        {#if run.failure}<FailureNotice failure={run.failure} sessionId={run.session_id} time={run.created_at} />{/if}
      </div>
    {/each}
  </div>
{:else}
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
              {@render result(run)}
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
{/if}
