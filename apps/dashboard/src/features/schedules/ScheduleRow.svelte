<script lang="ts">
  import MobileScheduleHeading from './MobileScheduleHeading.svelte'
  import CircleNotch from 'phosphor-svelte/lib/CircleNotchIcon'
  import { createQuery } from '@tanstack/svelte-query'
  import { toast } from 'svelte-sonner'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import More from 'phosphor-svelte/lib/DotsThreeIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { statusLabel, botWorkStatusLabel } from '$lib/i18n/status'
  import { navigate } from '$lib/navigation'
  import { copyText } from '$lib/copyText'
  import { Switch } from '$lib/components/ui/switch'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import * as Alert from '$lib/components/ui/alert-dialog'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import type { Schedule, ScheduleRun } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { cadence, runStatus, scheduleTitle, slot, updateCommand } from './format'
  import { scheduleActions } from './queries'
  let { task, expanded, onexpand }: { task: Schedule; expanded: boolean; onexpand: () => void } = $props()
  const device = useDeviceRuntime()
  const stack = useMobileStack()
  let limit = $state(20)
  let confirming = $state(false)
  let returned = $state<ScheduleRun | null>(null)
  const actions = scheduleActions(
    () => task.schedule_id,
    (run) => {
      returned = run
      if (!expanded) onexpand()
    },
  )
  const runs = createQuery(
    () => ({
      queryKey: [device.id, 'schedules', task.schedule_id, 'runs', limit],
      enabled: expanded,
      queryFn: ({ signal }) => device.api.getScheduleRuns(task.schedule_id, limit, signal),
    }),
    () => device.queryClient,
  )
  const history = $derived(
    returned && (runs.isFetching || !runs.data) && !runs.data?.some((r) => r.run_id === returned?.run_id)
      ? [returned, ...(runs.data ?? [])]
      : (runs.data ?? []),
  )
  const title = $derived(scheduleTitle(task.prompt))
  const target = $derived(
    task.target_state === null
      ? $t('schedule.deletedTarget')
      : typeof task.target_state === 'string'
        ? statusLabel(task.target_state, $t)
        : task.target_state.kind === 'idle'
          ? $t('state.idle')
          : botWorkStatusLabel(task.target_state, $t),
  )
  const abnormal = $derived(task.target_state === null || task.target_state === 'exited')
  async function copy() {
    if (await copyText(updateCommand(task.schedule_id, task.cron_expr))) toast.success($t('common.copied'))
    else toast.error($t('files.copyFailed'))
  }
</script>

{#snippet toggle()}
  <Switch
    bind:checked={() => task.enabled, (value) => actions.mutate(value ? 'enable' : 'disable')}
    disabled={actions.isPending}
    aria-label={$t(task.enabled ? 'schedule.disable' : 'schedule.enable') + ' ' + title}
  />
{/snippet}
{#snippet runLabel()}
  {#if actions.isPending && actions.variables === 'run'}<CircleNotch
      class="inline size-4 animate-spin"
    />{/if}
  {$t('schedule.run')}
{/snippet}
<article class="group border-b py-3">
  {#if isMobileShell() && expanded}
    <MobileScheduleHeading {title} {copy} />
    <p class="text-xs text-muted-foreground">{$t('schedule.next')}</p>
    <p class="mt-1 text-[28px] font-semibold tabular-nums">
      {slot(task.next_run_at, task.device_timezone, $currentLocale)}
    </p>
    <p class="mt-1 text-sm text-muted-foreground">
      {cadence(task.cron_expr, $currentLocale, $t)} · <code>{task.cron_expr}</code>
    </p>
    <div class="my-4 flex min-h-12 items-center justify-between border-y text-sm">
      {$t('schedule.enable')}{@render toggle()}
    </div>
    <button
      class="min-h-11 w-full rounded-item border"
      disabled={actions.isPending}
      onclick={() => actions.mutate('run')}
    >
      {@render runLabel()}
    </button>
  {:else}
    <div class="flex min-h-10 items-center gap-3">
      <button class="min-w-0 flex-1 text-left" aria-expanded={expanded} onclick={onexpand}>
        <span class="flex items-center gap-2">
          <strong class="truncate text-sm font-semibold">{title}</strong><Caret
            class={expanded ? 'size-3 shrink-0 rotate-90' : 'size-3 shrink-0'}
          />
          {#if !task.enabled}<small class="shrink-0 text-muted-foreground">
              {$t('schedule.disabled')}
            </small>{/if}
        </span>
        <span class="mt-1 block break-words text-13 text-muted-foreground">
          <span title={task.cron_expr}>{cadence(task.cron_expr, $currentLocale, $t)}</span> · → {task.target_name ??
            task.delivery_target_id} <span class:text-warning={abnormal}>({target})</span> · {task.enabled
            ? $t('schedule.next') + ' ' + slot(task.next_run_at, task.device_timezone, $currentLocale)
            : $t('schedule.noAuto')}
        </span>
      </button>
      <button
        class={[
          'hidden text-xs text-primary md:block',
          !expanded && 'md:opacity-0 group-hover:opacity-100 group-focus-within:opacity-100',
        ]}
        disabled={actions.isPending}
        onclick={() => actions.mutate('run')}
      >
        {@render runLabel()}
      </button>
      {@render toggle()}
      {#if !isMobileShell()}<Menu.Root>
          <Menu.Trigger class="p-1" aria-label={$t('schedule.title') + ' · ' + title}>
            <More class="size-5" />
          </Menu.Trigger>
          <Menu.Content>
            <Menu.Item disabled={actions.isPending} onSelect={() => actions.mutate('run')}>
              {$t('schedule.run')}
            </Menu.Item>
            <Menu.Item onSelect={copy}>{$t('schedule.copy')}</Menu.Item><Menu.Separator />
            <Menu.Item variant="destructive" onSelect={() => (confirming = true)}>
              {$t('schedule.delete')}
            </Menu.Item>
          </Menu.Content>
        </Menu.Root>{/if}
    </div>
  {/if}
  {#if actions.error}<p role="alert" class="text-sm text-destructive">{actions.error.message}</p>{/if}
  {#if expanded}
    <div class="mt-4 space-y-4 text-sm">
      {#if abnormal}<p class="text-warning">{target} · {$t('schedule.warning')}</p>{/if}
      <p class="whitespace-pre-wrap break-words border-l-2 pl-3">{task.prompt}</p>
      {#if isMobileShell()}<p class="text-13 text-muted-foreground">
          → {task.target_name ?? task.delivery_target_id} · {target}
        </p>{/if}
      <p class="text-xs leading-5 text-muted-foreground">
        <code>{task.cron_expr}</code> · Profile {task.profile_name ?? '—'} · Workspace {task.workspace_name ??
          '—'} · {$t('schedule.mode')} · {$t('schedule.zone')}
        {task.device_timezone}
      </p>
      <div>
        <h2 class="mb-2 font-medium">{$t('schedule.history')}</h2>
        {#if runs.error}<p role="alert" class="text-destructive">{runs.error.message}</p>{/if}
        {#each history as run (run.run_id)}
          {@const duration =
            run.duration_ms === null
              ? '—'
              : new Intl.NumberFormat($currentLocale, {
                  style: 'unit',
                  unit: 'second',
                  maximumFractionDigits: 1,
                }).format(run.duration_ms / 1000)}
          {#if isMobileShell()}
            <button
              class="flex min-h-[54px] w-full items-center justify-between text-left"
              disabled={!run.session_state}
              aria-label={$t('schedule.open') +
                ' ' +
                slot(run.scheduled_for, run.device_timezone, $currentLocale)}
              onclick={() => navigate('/chat/' + encodeURIComponent(run.session_id))}
            >
              <span>
                <time class="block tabular-nums" datetime={run.scheduled_for}>
                  {slot(run.scheduled_for, run.device_timezone, $currentLocale)}
                </time><small class="text-muted-foreground" class:text-destructive={run.status === 'failed'}>
                  ● {runStatus(run.status, $t)} · {duration}
                </small>
              </span>
              {#if run.session_state}<Caret class="size-4" />{/if}
            </button>
          {:else}<div
              class="grid min-h-9 grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)_auto_auto] items-center gap-2 text-xs tabular-nums"
            >
              <time datetime={run.scheduled_for}>
                {slot(run.scheduled_for, run.device_timezone, $currentLocale)}
              </time>
              <span class:text-destructive={run.status === 'failed'}>● {runStatus(run.status, $t)}</span>
              <span class="text-muted-foreground">{duration}</span>
              {#if run.session_state}<button
                  class="text-primary"
                  onclick={() => navigate('/chat/' + encodeURIComponent(run.session_id))}
                >
                  {$t('schedule.open')}
                </button>{/if}
            </div>{/if}
        {:else}{#if !runs.error}<p class="py-2 text-muted-foreground">
              {$t(runs.isPending ? 'common.loading' : 'schedule.emptyRuns')}
            </p>{/if}{/each}
        <div class="mt-2 flex justify-between gap-2 text-xs text-muted-foreground">
          {$t('schedule.historyNote')}
          {#if runs.data && runs.data.length >= limit}<button
              class="shrink-0 text-primary"
              onclick={() => (limit += 20)}
            >
              {$t('schedule.older')}
            </button>{/if}
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-4 text-xs">
        <button class="hidden text-primary md:block" onclick={copy}>{$t('schedule.copy')}</button>
        <button class="text-destructive" onclick={() => (confirming = true)}>{$t('schedule.delete')}…</button>
      </div>
    </div>
  {/if}
</article>
{#snippet summary()}<blockquote class="my-3 border-l-2 pl-3 text-sm">{title}</blockquote>
  <p class="text-sm text-muted-foreground">{$t('schedule.confirm')}</p>{/snippet}
{#if isMobileShell()}
  <Sheet.Root bind:open={confirming}>
    <BottomSheet dismiss={() => (confirming = false)} aria-describedby={undefined}>
      <Sheet.Title>{$t('schedule.delete')}</Sheet.Title>{@render summary()}
      <button
        class="mt-4 min-h-11 text-destructive"
        onclick={() => {
          stack?.back(() => actions.mutate('delete'))
        }}
      >
        {$t('common.delete')}
      </button>
      <button class="min-h-11" onclick={() => (confirming = false)}>{$t('common.cancel')}</button>
    </BottomSheet>
  </Sheet.Root>
{:else}
  <Alert.Root bind:open={confirming}>
    <Alert.Content>
      <Alert.Title>{$t('schedule.delete')}</Alert.Title>
      <Alert.Description class="border-l-2 pl-3">{title}</Alert.Description>
      <p>{$t('schedule.confirm')}</p>
      <Alert.Footer>
        <Alert.Cancel>{$t('common.cancel')}</Alert.Cancel><Alert.Action
          variant="destructive"
          onclick={() => actions.mutate('delete')}
        >
          {$t('common.delete')}
        </Alert.Action>
      </Alert.Footer>
    </Alert.Content>
  </Alert.Root>
{/if}
