<script lang="ts">
  import FailureNotice from '$lib/components/FailureNotice.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { toast } from 'svelte-sonner'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import ArrowElbowDownRightIcon from 'phosphor-svelte/lib/ArrowElbowDownRightIcon'
  import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon'
  import ClockIcon from 'phosphor-svelte/lib/ClockIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon'
  import HandPalmIcon from 'phosphor-svelte/lib/HandPalmIcon'
  import PauseIcon from 'phosphor-svelte/lib/PauseIcon'
  import PlayIcon from 'phosphor-svelte/lib/PlayIcon'
  import ProhibitIcon from 'phosphor-svelte/lib/ProhibitIcon'
  import QuotesIcon from 'phosphor-svelte/lib/QuotesIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import StopIcon from 'phosphor-svelte/lib/StopIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import XCircleIcon from 'phosphor-svelte/lib/XCircleIcon'
  import type { WorkflowDetailView, WorkflowListItemView, WorkflowNodeStatus, WorkflowNodeView, WorkflowState } from '../../api/types'
  import { ApiError, isAbortError } from '../../api/errors'
  import type { DeviceRuntime } from '../../device/runtime'
  import { dashboardClient } from '../../clients'
  import ClientIcon from '../../components/chat/ClientIcon.svelte'
  import { dashboardPath } from '$lib/navigation'
  import { t } from '$lib/i18n'
  import { sessionStateDotClass } from '$lib/sessionState'
  import { MessageResponse } from '$lib/components/ai-elements/message/index.js'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import { Skeleton } from '$lib/components/ui/skeleton/index.js'
  import * as Tabs from '$lib/components/ui/tabs/index.js'
  import * as AlertDialog from '$lib/components/ui/alert-dialog/index.js'
  import * as Tooltip from '$lib/components/ui/tooltip/index.js'
  import WorkflowProgress from './WorkflowProgress.svelte'
  import WorkflowStatusIcon from './WorkflowStatusIcon.svelte'
  import type { WorkflowReference } from './reference'
  import { activeNode, cancellableWorkflowStates, elapsedLabel, triggeringNode, waitingOn, workflowGroups, workflowStages } from './model'

  let {
    device,
    items,
    listLoading,
    listError,
    active,
    currentSessionId = null,
    currentSessionNodeId = null,
    selectedId = $bindable(null),
    onretry,
    onopensession,
    onquote,
  }: {
    device: DeviceRuntime
    items: WorkflowListItemView[] | undefined
    listLoading: boolean
    listError: Error | null
    active: boolean
    currentSessionId?: string | null
    currentSessionNodeId?: string | null
    selectedId?: string | null
    onretry: () => void
    onopensession: (sessionId: string, workflowId: string) => void
    onquote: (workflow: WorkflowReference) => void
  } = $props()

  let expandedNodeId = $state<string | null>(null)
  let cancelOpen = $state(false)
  let pendingAction = $state<'pause' | 'resume' | 'cancel' | null>(null)
  let failedExitSessionIds = $state<string[]>([])
  let showOlderFinished = $state(false)
  let handledSessionId = $state<string | null>(null)

  const detail = createQuery(() => ({
    queryKey: ['workflow', device.id, selectedId],
    queryFn: ({ signal }) => device.api.getWorkflow(selectedId!, signal),
    enabled: active && selectedId !== null,
    staleTime: 0,
  }), () => device.queryClient)

  const groups = $derived(workflowGroups(items ?? []))
  const recentFinished = $derived(groups.finished.filter(item => Date.now() - new Date(item.updated_at).getTime() <= 7 * 24 * 60 * 60 * 1000))
  const visibleFinished = $derived(showOlderFinished ? groups.finished : recentFinished)
  const workflow = $derived(detail.data)
  const observationError = $derived(items?.find(item => item.workflow_id === selectedId)?.observation_error)
  const stages = $derived(workflow ? workflowStages(workflow.nodes) : [])
  const currentNodeId = $derived(workflow?.nodes.find(node =>
    currentSessionNodeId
      ? node.node_id === currentSessionNodeId
      : currentSessionId !== null && node.session_id === currentSessionId
  )?.id ?? null)
  const activeCount = $derived(workflow?.nodes.filter(node => activeNode(node.status)).length ?? 0)
  const segment = 'h-full min-h-0! flex-none rounded-chip px-2.5 text-xs aria-selected:bg-card group-data-[variant=default]/tabs-list:aria-selected:shadow-sm dark:aria-selected:bg-[#45403d]'

  $effect(() => {
    if (!currentSessionId || handledSessionId === currentSessionId || items?.length !== 1) return
    handledSessionId = currentSessionId
    if (!selectedId) selectedId = items[0]!.workflow_id
  })

  $effect(() => {
    const trigger = workflow && triggeringNode(workflow)
    if (trigger && expandedNodeId === null) expandedNodeId = trigger.id
  })

  function workflowTone(state: WorkflowState): string {
    if (state === 'running') return 'text-busy'
    if (state === 'blocked') return 'text-interrupted'
    if (state === 'failed') return 'text-destructive'
    if (state === 'completed') return 'text-success'
    return 'text-inactive'
  }

  function nodeTone(status: WorkflowNodeStatus): string {
    if (status === 'running' || status === 'starting') return 'text-busy'
    if (status === 'waiting_for_interaction' || status === 'blocked') return 'text-interrupted'
    if (status === 'failed') return 'text-destructive'
    if (status === 'completed') return 'text-success'
    return 'text-inactive'
  }

  function workflowLabel(state: WorkflowState): string {
    return $t(`workflows.state.${state}` as 'workflows.state.running')
  }

  function nodeLabel(node: WorkflowNodeView): string {
    if (node.status === 'pending') {
      if (workflow?.state === 'failed') return $t('workflows.node.notStarted')
      if (workflow && waitingOn(node, workflow).length) return $t('workflows.node.waiting')
    }
    return $t(`workflows.node.${node.status}` as 'workflows.node.running')
  }

  function timeAgo(value: string): string {
    const minutes = Math.max(0, Math.round((Date.now() - new Date(value).getTime()) / 60_000))
    if (minutes < 60) return $t('workflows.minutesAgo', { count: minutes })
    const hours = Math.round(minutes / 60)
    if (hours < 24) return $t('workflows.hoursAgo', { count: hours })
    return $t('workflows.daysAgo', { count: Math.round(hours / 24) })
  }

  function selectWorkflow(id: string): void {
    selectedId = id
    expandedNodeId = null
    failedExitSessionIds = []
  }

  function showWorkflowList(): void {
    handledSessionId = currentSessionId
    selectedId = null
  }

  function toggleNode(id: string): void {
    expandedNodeId = expandedNodeId === id ? null : id
  }

  function nodeKeydown(event: KeyboardEvent, id: string): void {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault()
      toggleNode(id)
      return
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return
    event.preventDefault()
    const rows = Array.from((event.currentTarget as HTMLElement).closest('[data-workflow-stages]')?.querySelectorAll<HTMLElement>('[data-workflow-node]') ?? [])
    const index = rows.indexOf(event.currentTarget as HTMLElement)
    rows[index + (event.key === 'ArrowDown' ? 1 : -1)]?.focus()
  }

  async function control(action: 'pause' | 'resume'): Promise<void> {
    if (!workflow || pendingAction) return
    pendingAction = action
    try {
      const updated = await device.api.controlWorkflow(workflow.workflow_id, action)
      device.queryClient.setQueryData(['workflow', device.id, workflow.workflow_id], updated)
      onretry()
    } catch (cause) {
      if (isAbortError(cause)) return
      const message = cause instanceof ApiError && cause.code === 'state_conflict'
        ? $t('workflows.stateConflict')
        : cause instanceof Error ? cause.message : String(cause)
      toast.error(message, { duration: 6000 })
    } finally {
      pendingAction = null
    }
  }

  async function cancelWorkflow(): Promise<void> {
    if (!workflow || pendingAction) return
    pendingAction = 'cancel'
    try {
      const result = await device.api.cancelWorkflow(workflow.workflow_id)
      failedExitSessionIds = result.control.exit_request_failed_session_ids
      cancelOpen = false
      await Promise.all([detail.refetch(), Promise.resolve(onretry())])
    } catch (cause) {
      if (!isAbortError(cause)) toast.error(cause instanceof Error ? cause.message : String(cause), { duration: 6000 })
    } finally {
      pendingAction = null
    }
  }

  function openNodeSession(node: WorkflowNodeView): void {
    if (node.session_id && workflow) onopensession(node.session_id, workflow.workflow_id)
  }

  function firstFailedExitNode(): WorkflowNodeView | undefined {
    return workflow?.nodes.find(node => node.session_id && failedExitSessionIds.includes(node.session_id))
  }

  function sessionLabel(node: WorkflowNodeView): string {
    if (!node.session_id) return workflow?.state === 'blocked' ? nodeLabel(node) : $t('workflows.session.notStarted')
    if (node.session_state === 'waiting_for_interaction') return $t('workflows.session.waiting')
    if (node.session_state === 'busy' || node.session_state === 'starting' || node.session_state === 'created' || node.session_state === 'idle') return $t('workflows.session.working')
    if (node.session_state === 'error') return $t('workflows.state.failed')
    if (node.session_state === 'exited') return $t('workflows.session.exited')
    return $t('workflows.session.stopped')
  }

  function cwdName(cwd: string): string {
    return cwd.split('/').filter(Boolean).at(-1) ?? cwd
  }

  function nodeClientName(node: WorkflowNodeView): string {
    if (!node.client_type) return '—'
    return dashboardClient(node.client_type)?.displayName(node.client_key ?? undefined) ?? node.client_type
  }

  function revealNode(id: string): void {
    expandedNodeId = id
    requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-workflow-node-id="${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'nearest' }))
  }
</script>

{#snippet detailNavigation()}
  <div class="flex h-11 shrink-0 items-center px-2 max-lg:h-14"><Button variant="ghost" size="sm" class="h-7 pl-2 pr-3 text-13 text-heading touch-target:h-11" onclick={showWorkflowList}><ArrowLeftIcon class="size-4 touch-target:size-5" />{$t('workflows.back')}</Button></div>
{/snippet}

<Tooltip.Provider>
{#if selectedId === null}
  <div class="min-h-0 flex-1 overflow-auto overscroll-contain">
    {#if listError}
      <Empty.Root class="min-h-full p-8" role="alert">
        <Empty.Header><Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><WarningCircleIcon class="size-6" /></Empty.Media><Empty.Title>{$t('workflows.loadFailed')}</Empty.Title><Empty.Description>{listError.message}</Empty.Description></Empty.Header>
        <Button variant="outline" size="sm" onclick={onretry}><ArrowClockwiseIcon />{$t('common.retry')}</Button>
      </Empty.Root>
    {:else if listLoading}
      <div role="status" aria-label={$t('common.loading')} class="px-4 py-3">
        {#each [0, 1, 2] as row}<div class="space-y-2 border-b py-3"><div class="flex justify-between"><Skeleton class="h-3 w-2/3" /><Skeleton class="h-3 w-16" /></div><Skeleton class="h-1 w-full" /><Skeleton class={['h-3', row === 1 ? 'w-1/2' : 'w-1/3']} /></div>{/each}
      </div>
    {:else if !items?.length}
      <Empty.Root class="min-h-full p-8">
        <Empty.Header><Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><TreeStructureIcon class="size-6" /></Empty.Media><Empty.Title>{$t('workflows.empty')}</Empty.Title><Empty.Description>{$t('workflows.emptyDescription')}</Empty.Description></Empty.Header>
      </Empty.Root>
    {:else}
      <Tabs.Root value="active" class="min-w-0 gap-3 p-3">
        <Tabs.List aria-label={$t('workflows.title')} class="h-[30px] self-start rounded-action p-0.5 pointer-coarse:h-9">
          <Tabs.Trigger value="active" class={segment}>{$t('workflows.active')} <span class="text-muted-foreground tabular-nums">{groups.active.length}</span></Tabs.Trigger>
          <Tabs.Trigger value="finished" class={segment}>{$t('workflows.finished')} <span class="text-muted-foreground tabular-nums">{groups.finished.length}</span></Tabs.Trigger>
        </Tabs.List>
        {#each [{ key: 'active', items: groups.active }, { key: 'finished', items: visibleFinished }] as section (section.key)}
          <Tabs.Content value={section.key}>
            {#if section.key === 'finished' && !showOlderFinished}<p class="mb-1 px-1 text-xs font-medium text-muted-foreground">{$t('workflows.recent')}</p>{/if}
            <div class="-mx-1">
              {#each section.items as item (item.workflow_id)}
              <div class="group/row relative grid grid-cols-[minmax(0,1fr)_2.75rem] rounded-item hover:bg-muted [&+&]:before:absolute [&+&]:before:top-0 [&+&]:before:right-2 [&+&]:before:left-2 [&+&]:before:h-px [&+&]:before:bg-border [&+&]:hover:before:opacity-0 hover:[&+div]:before:opacity-0">
              <button type="button" class="block min-w-0 rounded-l-item px-2 py-2.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring" onclick={() => selectWorkflow(item.workflow_id)}>
                <span class="flex items-center gap-2"><span class="min-w-0 flex-1 truncate font-medium text-heading">{item.title}</span><span class={['inline-flex items-center gap-1.5 text-xs font-medium', workflowTone(item.state)]}><span class="size-1.5 rounded-full bg-current"></span>{workflowLabel(item.state)}</span></span>
                {#if section.key === 'active'}<span class="mt-1.5 block"><WorkflowProgress statuses={item.node_statuses.map(node => node.status)} label={$t('workflows.progress', { completed: item.agent_completed_count, total: item.agent_total_count })} /></span>{/if}
                <span class="mt-1.5 flex items-center gap-1.5 overflow-hidden text-xs whitespace-nowrap text-muted-foreground"><span>{item.agent_completed_count}/{item.agent_total_count} {section.key === 'active' ? $t('workflows.done') : $t('workflows.nodes')}</span>{#if item.agent_active_count}<span>·</span><span>{$t('workflows.activeCount', { count: item.agent_active_count })}</span>{/if}{#if item.current_phase_name}<span>·</span><span>{item.current_phase_name}</span>{/if}<span>·</span><span>{elapsedLabel(item.elapsed_ms)}</span>{#if section.key === 'finished'}<span>·</span><span>{timeAgo(item.updated_at)}</span>{/if}</span>
                {#if item.failure_message}<span class="mt-1.5 line-clamp-2 flex items-start gap-1.5 text-xs text-destructive"><XCircleIcon class="mt-0.5 size-3.5 shrink-0" weight="fill" />{item.failure_message}</span>{/if}
              </button>
              <span class="flex items-center justify-center"><Button variant="ghost" size="icon-sm" class="touch-target:size-11" aria-label={$t('bots.quote')} title={item.title} onclick={() => onquote(item)}><QuotesIcon /></Button></span>
              </div>
              {/each}
              {#if section.key === 'finished' && !showOlderFinished && recentFinished.length < groups.finished.length}<Button variant="ghost" size="sm" class="mt-1 w-full" onclick={() => { showOlderFinished = true }}>{$t('workflows.showOlder')}</Button>{/if}
            </div>
          </Tabs.Content>
        {/each}
      </Tabs.Root>
    {/if}
  </div>
{:else if detail.isError}
  <div class="flex min-h-0 flex-1 flex-col">
    {@render detailNavigation()}
    <Empty.Root class="min-h-0 flex-1 p-8" role="alert">
      <Empty.Header><Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><WarningCircleIcon class="size-6" /></Empty.Media><Empty.Title>{$t('workflows.loadFailed')}</Empty.Title><Empty.Description>{detail.error.message}</Empty.Description></Empty.Header>
      <Button variant="outline" size="sm" onclick={() => detail.refetch()}><ArrowClockwiseIcon />{$t('common.retry')}</Button>
    </Empty.Root>
  </div>
{:else if !workflow}
  <div class="flex min-h-0 flex-1 flex-col">
    {@render detailNavigation()}
    <div role="status" aria-label={$t('common.loading')} class="space-y-3 p-4"><Skeleton class="h-5 w-2/3" /><Skeleton class="h-1 w-full" /><Skeleton class="h-3 w-3/4" />{#each [0, 1] as _}<div class="space-y-2 border-t pt-3"><Skeleton class="h-4 w-32" /><Skeleton class="h-12 w-full" /><Skeleton class="h-12 w-full" /></div>{/each}</div>
  </div>
{:else}
  <div class="flex min-h-0 flex-1 flex-col">
    {#if workflow.origin?.application_id === 'schedule'}
      {@const scheduleId = workflow.origin.reference.split(':', 1)[0]!}
      <a class="flex items-center gap-2 border-b px-3 py-2 text-sm text-primary" href={dashboardPath('/schedules') + '?id=' + encodeURIComponent(scheduleId)}>
        <ClockIcon class="size-4" />{$t('schedule.source')} · {scheduleId}
      </a>
    {/if}
    <div class="flex min-h-11 shrink-0 flex-wrap items-center gap-1 px-2 max-lg:min-h-14">
      <Button variant="ghost" size="sm" class="h-7 pl-2 pr-3 text-13 text-heading touch-target:h-11" onclick={showWorkflowList}><ArrowLeftIcon class="size-4 touch-target:size-5" />{$t('workflows.back')}</Button>
      <div class="ml-auto flex flex-wrap items-center gap-1">
        <Button variant="ghost" size="sm" class="touch-target:h-11" onclick={() => onquote(workflow)}><QuotesIcon />{$t('bots.quote')}</Button>
        {#if workflow.state === 'running'}
          <Tooltip.Root><Tooltip.Trigger>{#snippet child({ props })}<Button {...props} variant="outline" size="sm" class="touch-target:h-11" disabled={pendingAction !== null} onclick={() => void control('pause')}>{#if pendingAction === 'pause'}<SpinnerGapIcon class="animate-spin" />{:else}<PauseIcon weight="fill" />{/if}{$t('workflows.pause')}</Button>{/snippet}</Tooltip.Trigger><Tooltip.Content>{$t('workflows.pauseHint')}</Tooltip.Content></Tooltip.Root>
        {:else if workflow.state === 'paused' || (workflow.state === 'blocked' && !workflow.blocked_reason)}
          <Button size="sm" class="touch-target:h-11" disabled={pendingAction !== null} onclick={() => void control('resume')}>{#if pendingAction === 'resume'}<SpinnerGapIcon class="animate-spin" />{:else}<PlayIcon weight="fill" />{/if}{$t('workflows.resume')}</Button>
        {/if}
        {#if cancellableWorkflowStates.has(workflow.state)}<Button variant="ghost" size="sm" class="text-muted-foreground hover:text-destructive touch-target:h-11" disabled={pendingAction !== null} onclick={() => { cancelOpen = true }}>{#if pendingAction === 'cancel'}<SpinnerGapIcon class="animate-spin" />{:else}<StopIcon weight="fill" />{/if}{$t('workflows.cancelControl')}</Button>{/if}
      </div>
    </div>
    <header class="shrink-0 border-b bg-surface px-4 pt-1 pb-3.5">
      <div class="flex items-start gap-3">
        <h2 class="min-w-0 flex-1 text-15 leading-5.5 font-semibold text-heading">{workflow.title}</h2>
        <span class={['flex h-5.5 shrink-0 items-center gap-1.5 text-xs font-medium', workflowTone(workflow.state)]}><span class="size-1.5 rounded-full bg-current"></span>{workflowLabel(workflow.state)}</span>
      </div>
      <div class="mt-2.5"><WorkflowProgress statuses={workflow.nodes.map(node => node.status)} label={$t('workflows.progress', { completed: workflow.agent_completed_count, total: workflow.agent_total_count })} /></div>
      <div class="mt-2 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs text-muted-foreground">
        <span class="tabular-nums">{$t('workflows.doneCount', { completed: workflow.agent_completed_count, total: workflow.agent_total_count })}</span>
        {#if activeCount}<span>·</span><span>{$t('workflows.activeCount', { count: activeCount })}</span>{/if}
        <span>·</span><span class="inline-flex items-center gap-1 tabular-nums"><ClockIcon class="size-3" />{elapsedLabel(workflow.elapsed_ms)}</span>
        <span>·</span><span class="inline-flex min-w-0 items-center gap-1" title={workflow.cwd}><FolderIcon class="size-3" /><span class="max-w-52 truncate">{cwdName(workflow.cwd)}</span></span>
      </div>
    </header>

    <div class="min-h-0 flex-1 overflow-auto overscroll-contain">
      {#if workflow.failure}
        <FailureNotice failure={workflow.failure} time={workflow.completed_at}/>
      {:else if workflow.failure_message}<p class="p-3 text-sm text-destructive">{workflow.failure_message}</p>{/if}
      {#if observationError}
        <p class="p-3 text-sm text-destructive">{observationError}</p>
      {/if}
      {#if (workflow.state === 'blocked' && workflow.blocked_reason) || workflow.state === 'failed'}
        {@const trigger = triggeringNode(workflow)}
        <div class={['grid grid-cols-[1rem_minmax(0,1fr)] gap-2.5 border-b px-4 py-2.5 text-13 leading-4.5', workflow.state === 'blocked' ? 'bg-interrupted/6' : 'bg-destructive/6']}>
          {#if workflow.state === 'blocked'}<HandPalmIcon weight="fill" class="mt-0.5 size-4 text-interrupted" />{:else}<XCircleIcon weight="fill" class="mt-0.5 size-4 text-destructive" />{/if}
          <div><strong class="font-semibold text-heading">{$t(workflow.state === 'blocked' ? 'workflows.blockedBy' : 'workflows.failedBy', { id: trigger?.id ?? '' })}</strong> {$t(workflow.state === 'blocked' ? 'workflows.blockedNotice' : 'workflows.failedNotice')}{#if trigger?.session_id}<div class="mt-2"><Button variant="outline" size="xs" onclick={() => openNodeSession(trigger)}><ArrowSquareOutIcon />{$t(workflow.state === 'blocked' ? 'workflows.openBlocked' : 'workflows.openFailed')}</Button></div>{/if}</div>
        </div>
      {:else if workflow.state === 'cancelled'}
        <div class="grid grid-cols-[1rem_minmax(0,1fr)] gap-2.5 border-b px-4 py-2.5 text-13 leading-4.5 text-muted-foreground"><ProhibitIcon class="mt-0.5 size-4 text-inactive" /><span><strong class="font-semibold text-heading">{$t('workflows.cancelledAt', { time: workflow.cancelled_at ? new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' }).format(new Date(workflow.cancelled_at)) : '' })}</strong> {$t('workflows.cancelledNotice')}</span></div>
      {/if}
      {#if failedExitSessionIds.length}
        {@const failedNode = firstFailedExitNode()}
        <div class="grid grid-cols-[1rem_minmax(0,1fr)] gap-2.5 border-b bg-busy/6 px-4 py-2.5 text-13 leading-4.5"><WarningCircleIcon weight="fill" class="mt-0.5 size-4 text-busy" /><div><strong class="font-semibold text-heading">{$t('workflows.exitFailed', { count: failedExitSessionIds.length })}</strong>{#if failedNode} {$t('workflows.mayStillRun', { id: failedNode.id })}<div class="mt-2"><Button variant="outline" size="xs" onclick={() => openNodeSession(failedNode)}><ArrowSquareOutIcon />{$t('workflows.openSession')}</Button></div>{/if}</div></div>
      {/if}

      <div data-workflow-stages class="mx-auto max-w-180 pb-5">
        {#each stages as stage (stage.number)}
          {@const phases = [...new Set(stage.nodes.map(node => node.phase))]}
          <section class="border-t first:border-t-0">
            <div class="sticky top-0 z-2 flex h-8 items-center gap-1.5 bg-surface px-4 text-xs text-muted-foreground"><strong class="font-semibold text-foreground">{$t('workflows.stage', { number: stage.number })}</strong>{#if phases.length === 1}<span>· {phases[0]}</span>{/if}{#if stage.nodes.length > 1}<span>· {$t('workflows.parallel', { count: stage.nodes.length })}</span>{/if}<span class="ml-auto tabular-nums">{stage.nodes.filter(node => node.status === 'completed').length}/{stage.nodes.length}</span></div>
            <div class="flex flex-col gap-px px-2 pb-1.5">
              {#each stage.nodes as node (node.id)}
                {@const feeds = workflow.nodes.filter(candidate => candidate.depends_on.includes(node.id))}
                <div data-workflow-node-id={node.id} class={['group/node relative rounded-item [--rowbg:var(--color-surface)] hover:bg-muted', expandedNodeId === node.id && 'bg-selected [--rowbg:var(--color-selected)]']}>
                  <div class="grid w-full grid-cols-[minmax(0,1fr)_1.75rem] items-start">
                  <button data-workflow-node type="button" aria-expanded={expandedNodeId === node.id} class="grid min-w-0 grid-cols-[1rem_minmax(0,1fr)] items-start gap-3 rounded-l-item py-2 pl-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring touch-target:py-2.5" onclick={() => toggleNode(node.id)} onkeydown={(event) => nodeKeydown(event, node.id)}>
                    <span class={['grid h-5 place-items-center', nodeTone(node.status)]}><WorkflowStatusIcon status={node.status} class="size-4" /></span>
                    <span class="min-w-0"><span class="flex h-5 items-center gap-2"><span class="min-w-0 flex-1 truncate font-medium text-heading">{node.title}</span><span class={['shrink-0 text-xs font-medium', nodeTone(node.status)]}>{nodeLabel(node)}</span></span><span class="mt-0.5 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs leading-4.5 text-muted-foreground"><code class="text-11 text-foreground">{node.id}</code>{#if phases.length !== 1}<span>·</span><span>{node.phase}</span>{/if}{#if node.depends_on.length}<span>·</span><span class="inline-flex items-center gap-1"><ArrowElbowDownRightIcon class="size-3" /><code class="text-11">{node.depends_on.join(', ')}</code></span>{/if}{#if node.id === currentNodeId}<span>·</span><span class="text-11 font-medium text-primary">{$t('workflows.thisSession')}</span>{/if}</span></span>
                  </button>
                  <span class="flex h-9 items-center justify-center">{#if node.session_id}<span class="text-muted-foreground/70 group-hover/node:hidden group-focus-within/node:hidden pointer-coarse:hidden">{#if expandedNodeId === node.id}<CaretUpIcon class="size-3" />{:else}<CaretDownIcon class="size-3" />{/if}</span><Button variant="ghost" size="icon-xs" class="hidden text-muted-foreground group-hover/node:inline-flex group-focus-within/node:inline-flex pointer-coarse:inline-flex" aria-label={$t('workflows.openSession')} onclick={() => openNodeSession(node)}><ArrowSquareOutIcon /></Button>{:else}<span class="text-muted-foreground/70">{#if expandedNodeId === node.id}<CaretUpIcon class="size-3" />{:else}<CaretDownIcon class="size-3" />{/if}</span>{/if}</span>
                  </div>
                  {#if node.status === 'waiting_for_interaction' && expandedNodeId !== node.id}<div class="-mt-0.5 pr-3 pb-2.5 pl-9"><Button size="xs" class="touch-target:h-9 touch-target:px-3 touch-target:text-13" onclick={() => openNodeSession(node)}><ArrowSquareOutIcon />{$t('workflows.answerInSession')}</Button></div>{/if}
                  {#if expandedNodeId === node.id}
                    <div class="pt-1 pr-3 pb-3.5 pl-9 text-xs">
                      {#if node.blocked_reason}<div class="mb-3 border-l-2 border-interrupted py-0.5 pl-2.5 text-13 leading-5"><strong class="mb-0.5 block text-xs font-semibold text-interrupted">{$t('workflows.blockedReason')}</strong>{node.blocked_reason}</div>{/if}
                      {#if node.failure}<FailureNotice failure={node.failure} sessionId={node.session_id} time={node.completed_at}/>{:else if node.failure_message}<div class="mb-3 border-l-2 border-destructive py-0.5 pl-2.5 text-13 leading-5"><strong class="mb-0.5 block text-xs font-semibold text-destructive">{$t('workflows.failure')}</strong>{node.failure_message}</div>{/if}
                      {#if node.id === currentNodeId}
                        {@const inputNodes = workflow.nodes.filter(candidate => node.depends_on.includes(candidate.id) && candidate.final_reply)}
                        {#each inputNodes as inputNode (inputNode.id)}
                          <details class="mb-3 border-l-2 border-primary/40 py-0.5 pl-2.5">
                            <summary class="cursor-pointer text-xs font-semibold text-heading">{$t('workflows.inputFrom', { id: inputNode.id })}</summary>
                            <div class="mt-2 text-13 leading-5"><MessageResponse content={inputNode.final_reply!} markdown variant="context" sessionId={inputNode.session_id ?? undefined} linkBase={workflow.cwd.endsWith('/') ? workflow.cwd : `${workflow.cwd}/`} /></div>
                          </details>
                        {/each}
                      {/if}
                      {#if node.status === 'cancelled' && workflow.state !== 'cancelled'}<p class="m-0 text-xs text-muted-foreground">{$t('workflows.stoppedBy', { id: triggeringNode(workflow)?.id ?? '' })}</p>{/if}
                      <dl class="mt-3 grid grid-cols-[4.75rem_minmax(0,1fr)] items-center gap-x-3 gap-y-1.5 leading-5">
                        <dt class="text-muted-foreground">{$t('workflows.session')}</dt><dd class="m-0 min-w-0">{#if node.session_id}<span class="inline-flex items-center gap-1.5"><span class={['size-1.5 rounded-full', sessionStateDotClass(node.session_state ?? '')]}></span>{sessionLabel(node)}</span>{:else}<span class="text-muted-foreground">{sessionLabel(node)}</span>{/if}</dd>
                        <dt class="text-muted-foreground">{$t('workflows.client')}</dt><dd class="m-0 min-w-0">{#if node.client_type}<span class="inline-flex min-w-0 items-center gap-1.5"><ClientIcon clientType={node.client_type} clientKey={node.client_key} class="size-3.5" /><span class="truncate">{nodeClientName(node)}</span></span>{:else}—{/if}</dd>
                        <dt class="text-muted-foreground">{$t('workflows.model')}</dt><dd class="m-0 min-w-0 truncate" title={node.model ?? undefined}>{node.model ?? '—'}</dd>
                        <dt class="text-muted-foreground">{$t('workflows.profile')}</dt><dd class="m-0 min-w-0 truncate">{node.execution_profile_name || node.execution_profile_id || '—'}</dd>
                        {#if node.depends_on.length}<dt class="text-muted-foreground">{$t('workflows.inputs')}</dt><dd class="m-0 flex min-w-0 flex-wrap gap-1">{#each node.depends_on as dependencyId}{@const dependency = workflow.nodes.find(candidate => candidate.id === dependencyId)}<button type="button" class="inline-flex h-5 items-center gap-1 rounded-chip bg-muted px-1.5 font-mono text-11 text-foreground hover:bg-border/70" onclick={() => revealNode(dependencyId)}>{#if dependency}<span class={['size-1.5 rounded-full', nodeTone(dependency.status).replace('text-', 'bg-')]}></span>{/if}{dependencyId}</button>{/each}</dd>{/if}
                        {#if feeds.length}<dt class="text-muted-foreground">{$t('workflows.feedsInto')}</dt><dd class="m-0 flex min-w-0 flex-wrap gap-1">{#each feeds as feed (feed.id)}<button type="button" class="inline-flex h-5 items-center gap-1 rounded-chip bg-muted px-1.5 font-mono text-11 text-foreground hover:bg-border/70" onclick={() => revealNode(feed.id)}><span class={['size-1.5 rounded-full', nodeTone(feed.status).replace('text-', 'bg-')]}></span>{feed.id}</button>{/each}</dd>{/if}
                      </dl>
                      {#if node.session_id}<div class="mt-3 flex flex-wrap gap-1"><Button variant={node.status === 'waiting_for_interaction' ? 'default' : 'outline'} size="xs" class="touch-target:h-9 touch-target:px-3 touch-target:text-13" onclick={() => openNodeSession(node)}><ArrowSquareOutIcon />{$t(node.status === 'waiting_for_interaction' ? 'workflows.answerInSession' : 'workflows.openSession')}</Button></div>{/if}
                    </div>
                  {/if}
                </div>
              {/each}
            </div>
          </section>
        {/each}
      </div>
    </div>
  </div>

  <AlertDialog.Root bind:open={cancelOpen}>
    <AlertDialog.Content>
      <AlertDialog.Header><AlertDialog.Title>{$t('workflows.cancelTitle')}</AlertDialog.Title><AlertDialog.Description class="text-left">{$t('workflows.cancelDescription')}</AlertDialog.Description></AlertDialog.Header>
      {@const activeNodes = workflow.nodes.filter(node => activeNode(node.status))}
      {#if activeNodes.length}<ul class="border-t">{#each activeNodes as node}<li class="flex h-7.5 items-center gap-2 border-b text-xs"><span class={['size-1.5 rounded-full', nodeTone(node.status).replace('text-', 'bg-')]}></span><code>{node.id}</code><span class="ml-auto text-muted-foreground">{nodeLabel(node)}</span></li>{/each}</ul>{/if}
      <AlertDialog.Footer><AlertDialog.Cancel disabled={pendingAction === 'cancel'}>{$t('workflows.keepRunning')}</AlertDialog.Cancel><AlertDialog.Action variant="destructive" disabled={pendingAction === 'cancel'} onclick={(event) => { event.preventDefault(); void cancelWorkflow() }}>{#if pendingAction === 'cancel'}<SpinnerGapIcon class="animate-spin" />{/if}{$t('workflows.cancel')}</AlertDialog.Action></AlertDialog.Footer>
    </AlertDialog.Content>
  </AlertDialog.Root>

{/if}
</Tooltip.Provider>
