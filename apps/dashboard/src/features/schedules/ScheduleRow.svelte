<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity'
  import ScheduleDetail from './ScheduleDetail.svelte'
  import ScheduleHistory from './ScheduleHistory.svelte'
  import { Button } from '$lib/components/ui/button'
  import Play from 'phosphor-svelte/lib/PlayIcon'
  import Transfer from 'phosphor-svelte/lib/ArrowsLeftRightIcon'
  import Trash from 'phosphor-svelte/lib/TrashIcon'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import TransferScheduleDialog from "./TransferScheduleDialog.svelte"
  import CircleNotch from 'phosphor-svelte/lib/CircleNotchIcon'
  import { createQuery } from '@tanstack/svelte-query'
  import CaretDown from 'phosphor-svelte/lib/CaretDownIcon'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import More from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { statusLabel, botWorkStatusLabel } from '$lib/i18n/status'
  import { dashboardPath } from '$lib/navigation'
  import { Switch } from '$lib/components/ui/switch'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import * as Alert from '$lib/components/ui/alert-dialog'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import type { Schedule, ScheduleRun } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { scheduleTopicPath, cadence, scheduleTitle, slot } from './format'
  import { scheduleActions } from './queries'
  let { task, expanded, onexpand }: { task: Schedule; expanded: boolean; onexpand: () => void } = $props()
  const device = useDeviceRuntime()
  const stack = useMobileStack()
  let pages = $state(1)
  const count = $derived(pages * 5)
  const limit = $derived(count + 1)
  let transferring = $state(false)
  let confirming = $state(false)
  let returned = $state<ScheduleRun | null>(null)
  const manual = new SvelteSet<string>()
  const actions = scheduleActions(
    () => task.schedule_id,
    (run) => {
      // Run now may return an existing slot. History does not include the trigger origin.
      if (task.last_run?.run_id !== run.run_id && !runs.data?.some(item => item.run_id === run.run_id)) {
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
    class={isMobileShell() && expanded ? "scale-125 mr-1" : ""}
    bind:checked={() => task.enabled, (value) => actions.mutate(value ? 'enable' : 'disable')}
    disabled={actions.isPending || topicUnavailable}
    aria-label={$t(task.enabled ? 'schedule.disable' : 'schedule.enable') + ' ' + title}
  />
{/snippet}
{#snippet menu()}
  <Menu.Root>
    <Menu.Trigger class={expanded ? 'grid size-8 place-items-center rounded-full border' : 'relative p-1'} aria-label={$t('bots.moreActions') + ' · ' + title}>
      <More class="size-5" />
    </Menu.Trigger>
    <Menu.Content align="end" class="w-max">
      {#if !expanded}
        <Menu.Item disabled={actions.isPending || topicUnavailable} onSelect={() => actions.mutate('run')}>
          {$t('schedule.run')}
        </Menu.Item>
      {/if}
      {#if task.delivery_target_kind === 'bot'}
        <Menu.Item onSelect={() => (transferring = true)}><Transfer />{$t('schedule.transfer')}…</Menu.Item>
      {/if}
      {#if !expanded || task.delivery_target_kind === 'bot'}<Menu.Separator />{/if}
      <Menu.Item variant="destructive" onSelect={() => (confirming = true)}>
        <Trash />{$t('schedule.delete')}…
      </Menu.Item>
    </Menu.Content>
  </Menu.Root>
{/snippet}
{#if expanded}
  <ScheduleDetail {task} {target} {abnormal} ontransfer={() => transferring = true} ondelete={() => confirming = true}>
    {#snippet controls()}
      <Button variant="outline" size="sm" class={isMobileShell() ? "h-11 flex-1 text-base" : ""} disabled={actions.isPending || topicUnavailable} onclick={() => actions.mutate('run')}>
        <Play />
        {#if actions.isPending && actions.variables === 'run'}<CircleNotch class="inline size-4 animate-spin" />{/if}
        {$t('schedule.run')}
      </Button>
      <span class={isMobileShell() ? "flex items-center gap-3 text-base" : "flex items-center gap-2 text-13"}>{$t('schedule.enable')}{@render toggle()}</span>
      {#if !isMobileShell()}{@render menu()}{/if}
    {/snippet}
    {#snippet records()}
      <ScheduleHistory {task} runs={history.slice(0, count)} {manual} />
      {#if runs.error}<ErrorToast message={runs.error} retry={() => runs.refetch()} />
      {:else if runs.isPending}<LoadingRows compact />
      {:else if history.length > count}<Button class={isMobileShell() ? "-ml-2 mt-1 h-11" : "-ml-2 mt-3"} variant="link" size="sm" onclick={() => (pages++)}>
          {$t('schedule.older')}{#if isMobileShell()}<CaretDown />{/if}
        </Button>
      {:else if !history.length}<p class="py-3 text-muted-foreground">{$t('schedule.emptyRuns')}</p>{/if}
    {/snippet}
  </ScheduleDetail>
{:else}
  <article class="relative border-b py-3">
    <div class="flex min-h-10 items-center gap-3">
      <button class="group flex min-w-0 flex-1 cursor-pointer items-center gap-3 text-left before:absolute before:inset-y-0 before:-inset-x-2 before:rounded-item before:transition-colors hover:before:bg-muted focus-visible:before:bg-muted" onclick={onexpand}>
        <span class="relative min-w-0 flex-1">
          <span class="flex items-center gap-2">
            <strong class="truncate text-sm font-semibold">{title}</strong>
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
        </span>
        <Caret weight="bold" class="relative size-4 shrink-0 text-muted-foreground/50 transition group-hover:text-primary group-focus-visible:text-primary motion-safe:group-hover:translate-x-0.5" />
      </button>
      {@render toggle()}
      {#if !isMobileShell()}{@render menu()}{/if}
    </div>
    {#if task.delivery_topic_id}
      <p class="pointer-events-none relative mt-1 wrap-anywhere text-13 text-muted-foreground">
        {#if topicPath}
          <a class="pointer-events-auto text-primary hover:underline" href={dashboardPath(topicPath)}>#{task.topic_title}</a>
          {#if task.topic_status === 'archived'} · {$t('botTopics.archived')}{/if}
        {:else}
          #{task.delivery_topic_id} · {$t('schedule.deletedTarget')}
        {/if}
      </p>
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
{#if transferring}
  <TransferScheduleDialog {task} onclose={() => (transferring = false)} />
{/if}
