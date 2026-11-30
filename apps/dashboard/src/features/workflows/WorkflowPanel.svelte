<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import { toast } from 'svelte-sonner'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import ArrowElbowDownRightIcon from 'phosphor-svelte/lib/ArrowElbowDownRightIcon'
  import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import ClockIcon from 'phosphor-svelte/lib/ClockIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import GraphIcon from 'phosphor-svelte/lib/GraphIcon'
  import HandPalmIcon from 'phosphor-svelte/lib/HandPalmIcon'
  import PauseIcon from 'phosphor-svelte/lib/PauseIcon'
  import PlayIcon from 'phosphor-svelte/lib/PlayIcon'
  import ProhibitIcon from 'phosphor-svelte/lib/ProhibitIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import StopIcon from 'phosphor-svelte/lib/StopIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import XCircleIcon from 'phosphor-svelte/lib/XCircleIcon'
  import type { WorkflowDetailView, WorkflowListItemView, WorkflowNodeStatus, WorkflowNodeView, WorkflowState } from '../../api/types'
  import { ApiError } from '../../api/errors'
  import type { DeviceRuntime } from '../../device/runtime'
  import { t } from '$lib/i18n'
  import { copyText } from '$lib/copyText'
  import { sessionStateDotClass } from '$lib/sessionState'
  import { statusLabel } from '$lib/i18n/status'
  import { MessageResponse } from '$lib/components/ai-elements/message/index.js'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import { Skeleton } from '$lib/components/ui/skeleton/index.js'
  import * as Tabs from '$lib/components/ui/tabs/index.js'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js'
  import * as AlertDialog from '$lib/components/ui/alert-dialog/index.js'
  import * as Dialog from '$lib/components/ui/dialog/index.js'
  import * as Tooltip from '$lib/components/ui/tooltip/index.js'
  import WorkflowProgress from './WorkflowProgress.svelte'
  import WorkflowStatusIcon from './WorkflowStatusIcon.svelte'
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
  } = $props()

  let expandedNodeId = $state<string | null>(null)
  let fullReplyNodeId = $state<string | null>(null)
  let instructionsNode = $state<WorkflowNodeView | null>(null)
  let cancelOpen = $state(false)
  let pendingAction = $state<'pause' | 'resume' | 'cancel' | null>(null)
  let failedExitSessionIds = $state<string[]>([])
  let showOlderFinished = $state(false)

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
  const stages = $derived(workflow ? workflowStages(workflow.nodes) : [])
  const currentNodeId = $derived(workflow?.nodes.find(node => currentSessionNodeId ? node.node_id === currentSessionNodeId : node.session_id === currentSessionId)?.id ?? null)
  const activeCount = $derived(workflow?.nodes.filter(node => activeNode(node.status)).length ?? 0)
  const pendingCount = $derived(workflow?.nodes.filter(node => node.status === 'pending').length ?? 0)
  const segment = 'h-full min-h-0! flex-none rounded-chip px-2.5 text-xs aria-selected:bg-card group-data-[variant=default]/tabs-list:aria-selected:shadow-sm dark:aria-selected:bg-[#45403d]'

  $effect(() => {
    if (selectedId || !currentSessionId || items?.length !== 1) return
    selectedId = items[0]!.workflow_id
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
      if (workflow && (workflow.state === 'blocked' || workflow.state === 'failed')) return $t('workflows.node.notStarted')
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
    fullReplyNodeId = null
    failedExitSessionIds = []
  }

  function toggleNode(id: string): void {
    expandedNodeId = expandedNodeId === id ? null : id
    if (expandedNodeId !== id) fullReplyNodeId = null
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

  async function copyShowCommand(): Promise<void> {
    if (workflow && await copyText(`pontia workflow show ${workflow.workflow_id}`)) toast.success($t('common.copied'))
  }

  async function control(action: 'pause' | 'resume'): Promise<void> {
    if (!workflow || pendingAction) return
    pendingAction = action
    try {
      const updated = await device.api.controlWorkflow(workflow.workflow_id, action)
      device.queryClient.setQueryData(['workflow', device.id, workflow.workflow_id], updated)
      onretry()
    } catch (cause) {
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
      toast.error(cause instanceof Error ? cause.message : String(cause), { duration: 6000 })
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
</script>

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
        <Empty.Header><Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><GraphIcon class="size-6" /></Empty.Media><Empty.Title>{$t('workflows.empty')}</Empty.Title><Empty.Description>{$t('workflows.emptyDescription')}</Empty.Description></Empty.Header>
        <code class="rounded-tooltip bg-muted px-2.5 py-1.5 text-xs">pontia workflow run --steps …</code>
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
              <button type="button" class="group relative block w-full rounded-item px-2 py-2.5 text-left outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring [&+&]:before:absolute [&+&]:before:top-0 [&+&]:before:right-2 [&+&]:before:left-2 [&+&]:before:h-px [&+&]:before:bg-border hover:before:opacity-0 hover:[&+button]:before:opacity-0" onclick={() => selectWorkflow(item.workflow_id)}>
                <span class="flex items-center gap-2"><span class="min-w-0 flex-1 truncate font-medium text-heading">{item.title}</span><span class={['inline-flex items-center gap-1.5 text-xs font-medium', workflowTone(item.state)]}><span class="size-1.5 rounded-full bg-current"></span>{workflowLabel(item.state)}</span></span>
                {#if section.key === 'active'}<span class="mt-1.5 block"><WorkflowProgress statuses={item.node_statuses.map(node => node.status)} label={$t('workflows.progress', { completed: item.agent_completed_count, total: item.agent_total_count })} /></span>{/if}
                <span class="mt-1.5 flex items-center gap-1.5 overflow-hidden text-xs whitespace-nowrap text-muted-foreground"><span>{item.agent_completed_count}/{item.agent_total_count} {section.key === 'active' ? $t('workflows.done') : $t('workflows.nodes')}</span>{#if item.agent_active_count}<span>·</span><span>{$t('workflows.activeCount', { count: item.agent_active_count })}</span>{/if}{#if item.current_phase_name}<span>·</span><span>{item.current_phase_name}</span>{/if}<span>·</span><span>{elapsedLabel(item.elapsed_ms)}</span>{#if section.key === 'finished'}<span>·</span><span>{timeAgo(item.updated_at)}</span>{/if}</span>
                {#if item.attention}<span class={['mt-1.5 line-clamp-2 flex items-start gap-1.5 text-xs', item.attention.status === 'failed' ? 'text-destructive' : 'text-interrupted']}><WorkflowStatusIcon status={item.attention.status} class="mt-0.5 size-3.5 shrink-0" /><span><strong class="font-medium">{item.attention.id} · {$t(`workflows.node.${item.attention.status}` as 'workflows.node.running')}</strong>{#if item.attention.reason_summary}<span class="block whitespace-pre-line">{item.attention.reason_summary}</span>{/if}</span></span>{:else if item.failure_message}<span class="mt-1.5 line-clamp-2 flex items-start gap-1.5 text-xs text-destructive"><XCircleIcon class="mt-0.5 size-3.5 shrink-0" weight="fill" />{item.failure_message}</span>{/if}
              </button>
              {/each}
              {#if section.key === 'finished' && !showOlderFinished && recentFinished.length < groups.finished.length}<Button variant="ghost" size="sm" class="mt-1 w-full" onclick={() => { showOlderFinished = true }}>{$t('workflows.showOlder')}</Button>{/if}
            </div>
          </Tabs.Content>
        {/each}
      </Tabs.Root>
    {/if}
  </div>
{:else if detail.isError}
  <Empty.Root class="min-h-full p-8" role="alert">
    <Empty.Header><Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><WarningCircleIcon class="size-6" /></Empty.Media><Empty.Title>{$t('workflows.loadFailed')}</Empty.Title><Empty.Description>{detail.error.message}</Empty.Description></Empty.Header>
    <Button variant="outline" size="sm" onclick={() => detail.refetch()}><ArrowClockwiseIcon />{$t('common.retry')}</Button>
    <Button variant="ghost" size="sm" onclick={() => { selectedId = null }}><ArrowLeftIcon />{$t('workflows.back')}</Button>
  </Empty.Root>
{:else if !workflow}
  <div role="status" aria-label={$t('common.loading')} class="space-y-3 p-4"><Skeleton class="h-3 w-24" /><Skeleton class="h-5 w-2/3" /><Skeleton class="h-1 w-full" /><Skeleton class="h-3 w-3/4" />{#each [0, 1] as _}<div class="space-y-2 border-t pt-3"><Skeleton class="h-4 w-32" /><Skeleton class="h-12 w-full" /><Skeleton class="h-12 w-full" /></div>{/each}</div>
{:else}
  <div class="flex min-h-0 flex-1 flex-col">
    <header class="shrink-0 border-b bg-surface px-4 pt-2 pb-3">
      {#if currentNodeId === null}<Button variant="ghost" size="xs" class="-ml-2 text-muted-foreground" onclick={() => { selectedId = null }}><ArrowLeftIcon />{$t('workflows.back')}</Button>{/if}
      <div class="mt-1 flex items-start gap-2">
        <h2 class="min-w-0 flex-1 text-15 leading-5.5 font-semibold text-heading">{workflow.title}</h2>
        <span class={['mt-0.5 inline-flex items-center gap-1.5 text-xs font-medium', workflowTone(workflow.state)]}><span class="size-1.5 rounded-full bg-current"></span>{workflowLabel(workflow.state)}</span>
        <DropdownMenu.Root>
          <DropdownMenu.Trigger>
            {#snippet child({ props })}<Button {...props} variant="ghost" size="icon-xs" class="-mt-1 -mr-1 text-muted-foreground" aria-label={$t('workflows.more')}><DotsThreeVerticalIcon weight="bold" /></Button>{/snippet}
          </DropdownMenu.Trigger>
          <DropdownMenu.Content align="end" class="min-w-52">
            <DropdownMenu.Item onclick={() => void copyShowCommand()}><CopyIcon />{$t('workflows.copyShow')}</DropdownMenu.Item>
            {#if cancellableWorkflowStates.has(workflow.state)}<DropdownMenu.Separator /><DropdownMenu.Item variant="destructive" onclick={() => { cancelOpen = true }}><StopIcon weight="fill" />{$t('workflows.cancelMenu')}</DropdownMenu.Item>{/if}
          </DropdownMenu.Content>
        </DropdownMenu.Root>
      </div>
      <div class="mt-2.5"><WorkflowProgress statuses={workflow.nodes.map(node => node.status)} label={$t('workflows.progress', { completed: workflow.agent_completed_count, total: workflow.agent_total_count })} /></div>
      <div class="mt-2 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs text-muted-foreground">
        <span>{$t('workflows.doneCount', { completed: workflow.agent_completed_count, total: workflow.agent_total_count })}</span>
        {#if activeCount}<span>·</span><span>{$t('workflows.activeCount', { count: activeCount })}</span>{/if}
        {#if pendingCount}<span>·</span><span>{$t('workflows.pendingCount', { count: pendingCount })}</span>{/if}
        <span>·</span><span class="inline-flex items-center gap-1"><ClockIcon class="size-3" />{elapsedLabel(workflow.elapsed_ms)}</span>
        <span>·</span><span class="inline-flex min-w-0 items-center gap-1 font-mono" title={workflow.cwd}><FolderIcon class="size-3" /><span class="max-w-52 truncate">{workflow.cwd}</span></span>
      </div>
      {#if workflow.state === 'running'}
        <div class="mt-3"><Tooltip.Root><Tooltip.Trigger>{#snippet child({ props })}<Button {...props} variant="outline" size="sm" disabled={pendingAction !== null} onclick={() => void control('pause')}>{#if pendingAction === 'pause'}<SpinnerGapIcon class="animate-spin" />{:else}<PauseIcon weight="fill" />{/if}{$t('workflows.pause')}</Button>{/snippet}</Tooltip.Trigger><Tooltip.Content>{$t('workflows.pauseHint')}</Tooltip.Content></Tooltip.Root></div>
      {:else if workflow.state === 'paused'}
        <div class="mt-3"><Button size="sm" disabled={pendingAction !== null} onclick={() => void control('resume')}>{#if pendingAction === 'resume'}<SpinnerGapIcon class="animate-spin" />{:else}<PlayIcon weight="fill" />{/if}{$t('workflows.resume')}</Button></div>
      {:else if workflow.state === 'blocked' || workflow.state === 'failed'}
        {@const trigger = triggeringNode(workflow)}
        {#if trigger?.session_id}<div class="mt-3"><Button variant="outline" size="sm" onclick={() => openNodeSession(trigger)}><ArrowSquareOutIcon />{$t(workflow.state === 'blocked' ? 'workflows.openBlocked' : 'workflows.openFailed')}</Button></div>{/if}
      {/if}
    </header>

    <div class="min-h-0 flex-1 overflow-auto overscroll-contain">
      {#if workflow.state === 'blocked' || workflow.state === 'failed'}
        {@const trigger = triggeringNode(workflow)}
        <div class={['grid grid-cols-[1rem_minmax(0,1fr)] gap-2.5 border-b px-4 py-2.5 text-13 leading-4.5', workflow.state === 'blocked' ? 'bg-interrupted/6' : 'bg-destructive/6']}>
          {#if workflow.state === 'blocked'}<HandPalmIcon weight="fill" class="mt-0.5 size-4 text-interrupted" />{:else}<XCircleIcon weight="fill" class="mt-0.5 size-4 text-destructive" />{/if}
          <span><strong class="font-semibold text-heading">{$t(workflow.state === 'blocked' ? 'workflows.blockedBy' : 'workflows.failedBy', { id: trigger?.id ?? '' })}</strong> {$t(workflow.state === 'blocked' ? 'workflows.blockedNotice' : 'workflows.failedNotice')}</span>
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
          <section class="border-t first:border-t-0">
            <div class="sticky top-0 z-2 flex h-8 items-center gap-1.5 bg-surface px-4 text-xs text-muted-foreground"><strong class="font-semibold text-foreground">{$t('workflows.stage', { number: stage.number })}</strong>{#if stage.nodes.length > 1}<span>· {$t('workflows.parallel', { count: stage.nodes.length })}</span>{/if}<span class="ml-auto tabular-nums">{stage.nodes.filter(node => node.status === 'completed').length}/{stage.nodes.length}</span></div>
            <div class="px-2 pb-1.5">
              {#each stage.nodes as node (node.id)}
                {@const waiting = waitingOn(node, workflow)}
                <div class="group/node relative [&+&]:before:absolute [&+&]:before:top-0 [&+&]:before:right-2 [&+&]:before:left-9 [&+&]:before:h-px [&+&]:before:bg-border has-[>[aria-expanded=true]]:before:opacity-0 has-[>[aria-expanded=true]]:[&+div]:before:opacity-0 hover:before:opacity-0 hover:[&+div]:before:opacity-0">
                  <div class={['grid w-full grid-cols-[minmax(0,1fr)_1.5rem] items-start rounded-item hover:bg-muted', expandedNodeId === node.id && 'bg-selected']}>
                  <button data-workflow-node type="button" aria-expanded={expandedNodeId === node.id} class="grid min-w-0 grid-cols-[1rem_minmax(0,1fr)] items-start gap-3 rounded-l-item p-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring" onclick={() => toggleNode(node.id)} onkeydown={(event) => nodeKeydown(event, node.id)}>
                    <span class={['grid h-5 place-items-center', nodeTone(node.status)]}><WorkflowStatusIcon status={node.status} class="size-4" /></span>
                    <span class="min-w-0"><span class="flex h-5 items-center gap-2"><span class="min-w-0 flex-1 truncate font-medium text-heading">{node.title}</span><span class={['shrink-0 text-xs font-medium', nodeTone(node.status)]}>{nodeLabel(node)}</span></span><span class="mt-0.5 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs leading-4.5 text-muted-foreground"><code class="text-11 text-foreground">{node.id}</code><span>·</span><span>{node.phase}</span><span>·</span>{#if node.depends_on.length}<span class="inline-flex items-center gap-1"><ArrowElbowDownRightIcon class="size-3" /><code class="text-11">{node.depends_on.join(', ')}</code></span>{:else}<span>{$t('workflows.startNode')}</span>{/if}{#if node.id === currentNodeId}<span>·</span><span class="text-11 font-medium text-primary">{$t('workflows.thisSession')}</span>{/if}{#if expandedNodeId}{#if node.depends_on.includes(expandedNodeId)}<span>·</span><span class="text-11 font-medium text-primary">{$t('workflows.waitsOnThis')}</span>{/if}{#if workflow.nodes.find(candidate => candidate.id === expandedNodeId)?.depends_on.includes(node.id)}<span>·</span><span class="text-11 font-medium text-primary">{$t('workflows.input')}</span>{/if}{/if}</span></span>
                  </button>
                  <span class="flex h-9 items-center justify-end pr-2">{#if node.session_id}<Button variant="ghost" size="icon-xs" class="opacity-0 group-hover/node:opacity-100 group-focus-within/node:opacity-100 pointer-coarse:opacity-100" aria-label={$t('workflows.openSession')} onclick={() => openNodeSession(node)}><ArrowSquareOutIcon /></Button>{/if}</span>
                  </div>
                  {#if expandedNodeId === node.id}
                    <div class="pt-2 pr-2 pb-3 pl-9 text-xs">
                      <dl class="mb-3 grid grid-cols-[4.5rem_minmax(0,1fr)] gap-x-3 gap-y-1 leading-4.5">
                        <dt class="text-muted-foreground">{$t('workflows.session')}</dt><dd class="m-0 flex min-w-0 flex-wrap items-center gap-x-2">{#if node.session_id}<span class={['size-1.5 rounded-full', sessionStateDotClass(node.session_state ?? '')]}></span><span>{statusLabel(node.session_state ?? 'unknown', $t)}</span><code class="break-all text-11 text-muted-foreground">{node.session_id}</code>{:else}<span class="text-muted-foreground">—</span>{/if}</dd>
                        <dt class="text-muted-foreground">{$t('workflows.profile')}</dt><dd class="m-0">{node.execution_profile_id ?? '—'}</dd>
                        {#if node.depends_on.length}<dt class="text-muted-foreground">{$t('workflows.inputs')}</dt><dd class="m-0 flex flex-wrap gap-x-2">{#each node.depends_on as dependencyId}{@const dependency = workflow.nodes.find(candidate => candidate.id === dependencyId)}<span class="inline-flex items-center gap-1 font-mono text-11">{#if dependency}<span class={['size-1.5 rounded-full', nodeTone(dependency.status).replace('text-', 'bg-')]}></span>{/if}{dependencyId}</span>{/each}</dd>{/if}
                        {#if waiting.length}<dt class="text-muted-foreground">{$t('workflows.waitingOn')}</dt><dd class="m-0 font-mono text-11">{waiting.map(candidate => candidate.id).join(', ')}</dd>{/if}
                      </dl>
                      {#if node.id === currentNodeId}
                        {@const inputNodes = workflow.nodes.filter(candidate => node.depends_on.includes(candidate.id) && candidate.final_reply)}
                        {#each inputNodes as inputNode (inputNode.id)}
                          <details class="mb-3 border-l-2 border-primary/40 py-0.5 pl-2.5">
                            <summary class="cursor-pointer text-xs font-semibold text-heading">{$t('workflows.inputFrom', { id: inputNode.id })}</summary>
                            <div class="mt-2 text-13 leading-5"><MessageResponse content={inputNode.final_reply!} markdown variant="context" sessionId={inputNode.session_id ?? undefined} linkBase={workflow.cwd.endsWith('/') ? workflow.cwd : `${workflow.cwd}/`} /></div>
                          </details>
                        {/each}
                      {/if}
                      {#if node.blocked_reason}<div class="mb-3 border-l-2 border-interrupted py-0.5 pl-2.5 text-13 leading-4.5"><strong class="mb-0.5 block text-xs font-semibold text-interrupted">{$t('workflows.blockedReason')}</strong>{node.blocked_reason}</div>{/if}
                      {#if node.failure_message}<div class="mb-3 border-l-2 border-destructive py-0.5 pl-2.5 text-13 leading-4.5"><strong class="mb-0.5 block text-xs font-semibold text-destructive">{$t('workflows.failure')}</strong>{node.failure_message}</div>{/if}
                      {#if node.status === 'completed' && node.final_reply}<div class="mb-0.5 flex h-6 items-center justify-between text-xs font-medium text-muted-foreground"><span>{$t('workflows.finalReply')}</span><Button variant="ghost" size="icon-xs" aria-label={$t('workflows.copyReply')} onclick={() => void copyText(node.final_reply!).then(copied => copied && toast.success($t('common.copied')))}><CopyIcon /></Button></div><div class={['relative text-13 leading-5', fullReplyNodeId !== node.id && 'max-h-40 overflow-hidden after:absolute after:inset-x-0 after:bottom-0 after:h-10 after:bg-linear-to-b after:from-transparent after:to-surface']}><MessageResponse content={node.final_reply} markdown variant="context" sessionId={node.session_id ?? undefined} linkBase={workflow.cwd.endsWith('/') ? workflow.cwd : `${workflow.cwd}/`} /></div>{#if fullReplyNodeId !== node.id}<Button variant="link" size="xs" class="mt-1 px-0" onclick={() => { fullReplyNodeId = node.id }}>{$t('workflows.showFullReply')}<CaretDownIcon /></Button>{/if}{/if}
                      {#if node.status === 'cancelled' && workflow.state !== 'cancelled'}<p class="m-0 text-xs text-muted-foreground">{$t('workflows.stoppedBy', { id: triggeringNode(workflow)?.id ?? '' })}</p>{/if}
                      <div class="mt-3 flex flex-wrap gap-1">{#if node.session_id}<Button variant={node.status === 'blocked' || node.status === 'waiting_for_interaction' ? 'default' : 'outline'} size="xs" onclick={() => openNodeSession(node)}><ArrowSquareOutIcon />{$t(node.status === 'waiting_for_interaction' ? 'workflows.answerInSession' : 'workflows.openSession')}</Button>{/if}<Button variant="ghost" size="xs" onclick={() => { instructionsNode = node }}><FileTextIcon />{$t('workflows.instructions')}</Button></div>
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

  <Dialog.Root open={instructionsNode !== null} onOpenChange={(open) => { if (!open) instructionsNode = null }}>
    <Dialog.Content class="sm:max-w-lg">
      <Dialog.Header><Dialog.Title>{$t('workflows.instructionsTitle', { id: instructionsNode?.id ?? '' })}</Dialog.Title><Dialog.Description>{$t('workflows.instructionsDescription')}</Dialog.Description></Dialog.Header>
      <div class="max-h-[50vh] overflow-auto whitespace-pre-wrap rounded-item bg-muted p-3 font-mono text-xs leading-5">{instructionsNode?.instructions}</div>
    </Dialog.Content>
  </Dialog.Root>
{/if}
</Tooltip.Provider>
