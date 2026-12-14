<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity'
  import ScheduleDetail from './ScheduleDetail.svelte'
  import ScheduleHistory from './ScheduleHistory.svelte'
  import { Button } from '$lib/components/ui/button'
  import Play from 'phosphor-svelte/lib/PlayIcon'
  import Transfer from 'phosphor-svelte/lib/ArrowsLeftRightIcon'
  import Trash from 'phosphor-svelte/lib/TrashIcon'
  import FailureNotice from '$lib/components/FailureNotice.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import EditSchedulePrompts from './EditSchedulePrompts.svelte'
  import TransferScheduleDialog from "./TransferScheduleDialog.svelte"
  import MobileScheduleHeading from './MobileScheduleHeading.svelte'
  import CircleNotch from 'phosphor-svelte/lib/CircleNotchIcon'
  import { createQuery } from '@tanstack/svelte-query'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import More from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { statusLabel, botWorkStatusLabel } from '$lib/i18n/status'
  import { dashboardPath, navigate } from '$lib/navigation'
  import { Switch } from '$lib/components/ui/switch'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import * as Alert from '$lib/components/ui/alert-dialog'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import type { Schedule, ScheduleRun } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { scheduleTopicPath, cadence, runPath, runStatus, scheduleTitle, slot } from './format'
  import { scheduleActions } from './queries'
  let { task, expanded, onexpand }: { task: Schedule; expanded: boolean; onexpand: () => void } = $props()
  const device = useDeviceRuntime()
  const stack = useMobileStack()
  const desktopDetail = $derived(!isMobileShell() && expanded)
  let pages = $state(1)
  const count = $derived(pages * (desktopDetail ? 5 : 20))
  const limit = $derived(desktopDetail ? count + 1 : count)
  let editing = $state(false)
  let transferring = $state(false)
  let confirming = $state(false)
  let returned = $state<ScheduleRun | null>(null)
  const manual = new SvelteSet<string>()
  const actions = scheduleActions(
    () => task.schedule_id,
    (run) => {
      // Run now may return an existing slot. History does not include the trigger origin.
      if (!isMobileShell() && task.last_run?.run_id !== run.run_id && !runs.data?.some(item => item.run_id === run.run_id)) {
        manual.add(run.run_id)
      }
      returned = run
      if (!expanded && isMobileShell()) onexpand()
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
  const title = $derived(scheduleTitle(task))
  const target = $derived(
    task.target_state === null
      ? $t('schedule.deletedTarget')
      : typeof task.target_state === 'string'
        ? statusLabel(task.target_state, $t)
        : task.target_state.kind === 'idle'
          ? $t('state.idle')
          : botWorkStatusLabel(task.target_state, $t),
  )
  const topicPath = $derived(scheduleTopicPath(task))
  const topicUnavailable = $derived(!!task.delivery_topic_id && task.topic_status !== 'open')
  const abnormal = $derived(task.target_state === null || task.target_state === 'exited' || task.target_state === 'error')
</script>

{#snippet toggle()}
  <Switch
    bind:checked={() => task.enabled, (value) => actions.mutate(value ? 'enable' : 'disable')}
    disabled={actions.isPending || topicUnavailable}
    aria-label={$t(task.enabled ? 'schedule.disable' : 'schedule.enable') + ' ' + title}
  />
{/snippet}
{#snippet runLabel()}
  {#if actions.isPending && actions.variables === 'run'}<CircleNotch
      class="inline size-4 animate-spin"
    />{/if}
  {$t('schedule.run')}
{/snippet}
{#snippet menu()}
  <Menu.Root>
    <Menu.Trigger class={desktopDetail ? 'grid size-8 place-items-center rounded-full border' : 'p-1'} aria-label={$t('bots.moreActions') + ' · ' + title}>
      <More class="size-5" />
    </Menu.Trigger>
    <Menu.Content align="end" class="w-max">
      {#if !desktopDetail}
        <Menu.Item disabled={actions.isPending || topicUnavailable} onSelect={() => actions.mutate('run')}>
          {$t('schedule.run')}
        </Menu.Item>
      {/if}
      {#if task.delivery_target_kind === 'bot'}
        <Menu.Item onSelect={() => (transferring = true)}><Transfer />{$t('schedule.transfer')}…</Menu.Item>
      {/if}
      {#if !desktopDetail || task.delivery_target_kind === 'bot'}<Menu.Separator />{/if}
      <Menu.Item variant="destructive" onSelect={() => (confirming = true)}>
        <Trash />{$t('schedule.delete')}…
      </Menu.Item>
    </Menu.Content>
  </Menu.Root>
{/snippet}
{#if desktopDetail}
  <ScheduleDetail {task} {target} {abnormal}>
    {#snippet controls()}
      <Button variant="outline" size="sm" disabled={actions.isPending || topicUnavailable} onclick={() => actions.mutate('run')}>
        <Play />{@render runLabel()}
      </Button>
      <span class="flex items-center gap-2 text-13">{$t('schedule.enable')}{@render toggle()}</span>
      {@render menu()}
    {/snippet}
    {#snippet records()}
      <ScheduleHistory {task} runs={history.slice(0, count)} {manual} />
      {#if runs.error}<ErrorToast message={runs.error} retry={() => runs.refetch()} />
      {:else if runs.isPending}<LoadingRows compact />
      {:else if history.length > count}<Button class="-ml-2 mt-3" variant="link" size="sm" onclick={() => (pages++)}>{$t('schedule.older')}</Button>
      {:else if !history.length}<p class="py-3 text-muted-foreground">{$t('schedule.emptyRuns')}</p>{/if}
    {/snippet}
  </ScheduleDetail>
{:else}
<article class="group border-b py-3">
  {#if isMobileShell() && expanded}
    <MobileScheduleHeading {title} />
    <p class="text-xs text-muted-foreground">{$t('schedule.next')}</p>
    <p class="mt-1 text-28 font-semibold tabular-nums">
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
      disabled={actions.isPending || topicUnavailable}
      onclick={() => actions.mutate('run')}
    >
      {@render runLabel()}
    </button>
  {:else}
    <div class="flex min-h-10 items-center gap-3">
      <button class="min-w-0 flex-1 text-left" aria-expanded={isMobileShell() ? expanded : undefined} onclick={onexpand}>
        <span class="flex items-center gap-2">
          <strong class="truncate text-sm font-semibold">{title}</strong><Caret
            class="size-3 shrink-0"
          />
          {#if !task.enabled}<small class="shrink-0 text-muted-foreground">
              {$t('schedule.disabled')}
            </small>{/if}
        </span>
        <span class="mt-1 block break-words text-13 text-muted-foreground">
          {#if task.workflow}{task.workflow.nodes.length} {$t('workflows.nodes')} · {/if}<span title={task.cron_expr}>{cadence(task.cron_expr, $currentLocale, $t)}</span> · → {task.target_name ??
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
        disabled={actions.isPending || topicUnavailable}
        onclick={() => actions.mutate('run')}
      >
        {@render runLabel()}
      </button>
      {@render toggle()}
      {#if !isMobileShell()}{@render menu()}{/if}
    </div>
  {/if}
  {#if task.delivery_topic_id}
    <p class="mt-1 wrap-anywhere text-13 text-muted-foreground">
      {#if topicPath}
        <a class="text-primary hover:underline" href={dashboardPath(topicPath)}>#{task.topic_title}</a>
        {#if task.topic_status === 'archived'} · {$t('botTopics.archived')}{/if}
      {:else}
        #{task.delivery_topic_id} · {$t('schedule.deletedTarget')}
      {/if}
    </p>
  {/if}
  {#if expanded}
    <div class="mt-4 space-y-4 text-sm">
      {#if abnormal}<p class="text-warning">{target} · {$t('schedule.warning')}</p>{/if}
      <div class="flex items-center justify-between gap-3">
        <h3 class="font-medium">{$t('schedule.prompt')}</h3>
        <button class="min-h-9 px-2 text-primary hover:underline" onclick={() => (editing = true)}>{$t('common.edit')}</button>
      </div>
      {#if task.workflow}
        <ol class="space-y-2 border-l-2 pl-3">
          {#each task.workflow.nodes as node (node.id)}
            <li>
              <strong>{node.title}</strong> · {node.phase} · {node.execution_profile_name ?? node.execution_profile_id}
              <p class="text-xs text-muted-foreground"><code>{node.id}</code>{#if node.depends_on.length} ← {node.depends_on.join(', ')}{/if}</p>
              <p class="whitespace-pre-wrap break-words">{node.instructions}</p>
            </li>
          {/each}
        </ol>
      {:else}<p class="whitespace-pre-wrap break-words border-l-2 pl-3">{task.prompt}</p>{/if}
      {#if isMobileShell()}<p class="text-13 text-muted-foreground">
          → {task.target_name ?? task.delivery_target_id} · {target}
        </p>{/if}
      <p class="text-xs leading-5 text-muted-foreground">
        <code>{task.cron_expr}</code> · {#if task.workflow}{task.workflow.nodes.length} {$t('workflows.nodes')}{:else}Profile {task.profile_name ?? '—'}{/if} · {$t(`schedule.policy.${task.overlap_policy}`)} · Workspace {task.workspace_name ??
          '—'} · {$t('schedule.mode')} · {$t('schedule.zone')}
        {task.device_timezone}
      </p>
      <div>
        <h2 class="mb-2 font-medium">{$t('schedule.history')}</h2>
        {#if runs.error}<ErrorToast message={runs.error} retry={() => runs.refetch()} />{/if}
        {#each history as run (run.run_id)}
          {@const path = runPath(task, run)}
          {@const openLabel = run.workflow_id ? $t('workflows.openReference', { title }) : $t('schedule.open')}
          {@const duration =
            run.duration_ms === null
              ? '—'
              : new Intl.NumberFormat($currentLocale, {
                  style: 'unit',
                  unit: 'second',
                  maximumFractionDigits: 1,
                }).format(run.duration_ms / 1000)}
            <button
              class="flex min-h-[54px] w-full items-center justify-between text-left"
              disabled={!path}
              aria-label={openLabel +
                ' ' +
                slot(run.scheduled_for, run.device_timezone, $currentLocale)}
              onclick={() => path && navigate(path)}
            >
              <span>
                <time class="block tabular-nums" datetime={run.scheduled_for}>
                  {slot(run.scheduled_for, run.device_timezone, $currentLocale)}
                </time><small class="text-muted-foreground" class:text-destructive={run.status === 'failed'}>
                  ● {runStatus(run, $t)} · {duration}
                </small>
              </span>
              {#if path}<Caret class="size-4" />{/if}
            </button>
          {#if run.failure}<FailureNotice failure={run.failure} sessionId={run.session_id} time={run.created_at}/>{:else if run.skip_reason}<p class="text-xs text-muted-foreground">{run.skip_reason}</p>{/if}
        {:else}{#if runs.isPending}<LoadingRows compact />{:else if !runs.error}<p class="py-2 text-muted-foreground">
              {$t('schedule.emptyRuns')}
            </p>{/if}{/each}
        <div class="mt-2 flex justify-between gap-2 text-xs text-muted-foreground">
          {$t('schedule.historyNote')}
          {#if runs.data && runs.data.length >= limit}<button
              class="shrink-0 text-primary"
              onclick={() => (pages++)}
            >
              {$t('schedule.older')}
            </button>{/if}
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-4 text-xs">
        {#if task.delivery_target_kind === 'bot'}
          <button class="text-primary" onclick={() => (transferring = true)}>{$t('schedule.transfer')}…</button>
        {/if}
        <button class="text-destructive" onclick={() => (confirming = true)}>{$t('schedule.delete')}…</button>
      </div>
    </div>
  {/if}
</article>
{/if}
{#if actions.error}<ErrorToast message={actions.error} />{/if}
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
{#if editing && isMobileShell()}
  <EditSchedulePrompts {task} onclose={() => (editing = false)} />
{/if}
{#if transferring}
  <TransferScheduleDialog {task} onclose={() => (transferring = false)} />
{/if}
