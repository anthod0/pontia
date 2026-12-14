<script lang="ts">
  import MobilePanelEntry from '../../../shell/mobile/MobilePanelEntry.svelte'
  import MobileDeviceMenuItems from '../../../shell/mobile/MobileDeviceMenuItems.svelte'
  import { onDestroy, onMount, tick } from 'svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import {
    useSessionPanel,
    type SessionPanelTab,
  } from '../../../components/chat/sessionPanel/sessionPanelContext.svelte'
  import { clientSessionLabel } from '../../../clients'
  import { t } from '$lib/i18n'
  import SessionStateDot from './SessionStateDot.svelte'
  import { navigate } from '$lib/navigation'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { sessionRecentFiles, withSessionRecentFile } from '$lib/sessionRecentFiles'
  import { sessionChatTitle } from '$lib/session-chat/sessionChat'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useDeviceRuntime } from '../../../device/context'
  import type { SessionView } from '../../../api/types'
  import type { FilePreviewTarget } from '../../../components/chat/filePreviewContext'
  import MobileSessionFilesScreen from './MobileSessionFilesScreen.svelte'
  import MobileSessionGitScreen from './MobileSessionGitScreen.svelte'
  import MobileFilePreviewScreen from './MobileFilePreviewScreen.svelte'
  import MobileSessionActionItems from './MobileSessionActionItems.svelte'
  import MobileWorkflowScreen from '../../../features/workflows/MobileWorkflowScreen.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import type { WorkflowReference } from '../../../features/workflows/reference'
  import { createWorkflowReferenceDraft } from '../../../features/workflows/referenceDraft.svelte'
  let {
    session,
    open = $bindable(false),
    pin,
    archive,
    compact,
    exit,
    rename,
    compacting = false,
    fromList = false,
  }: {
    session: SessionView
    open: boolean
    pin: () => void
    archive: () => void
    compact: () => void
    exit: () => void
    rename: () => void
    compacting?: boolean
    fromList?: boolean
  } = $props()
  const device = useDeviceRuntime(),
    stack = useMobileStack()!
  const panel = useSessionPanel()!
  const recent = panel.recentFiles(device)
  const sessionWorkflow = createQuery(() => ({
    queryKey: ['session-workflow', device.id, session.session_id],
    queryFn: ({ signal }) => device.api.getSessionWorkflow(session.session_id, signal),
    enabled: !fromList,
  }), () => device.queryClient)
  let activeLayer: string | undefined
  $effect(() =>
    fromList
      ? undefined
      : panel.attach({ device, sessionId: session.session_id, workspaceId: session.workspace_id })
  )
  function openWorkspace(tab: SessionPanelTab) {
    if (fromList) {
      panel.mobileEntry = { sessionId: session.session_id, tab }
      void navigate('/chat/' + encodeURIComponent(session.session_id))
      return
    }
    panel.tab = tab
    panel.file.entry = null
    panel.git.reset()
    activeLayer = stack.open({
      title: $t(tab === 'files' ? 'files.title' : 'git.title'),
      subtitle: sessionChatTitle(session, $t),
      content: tab === 'files' ? files : git,
    })
  }
  function openWorkflows() {
    panel.tab = 'workflows'
    panel.workflowId = sessionWorkflow.data?.agent_node?.workflow_id ?? null
    activeLayer = stack.open({
      title: $t('workflows.title'),
      subtitle: sessionChatTitle(session, $t),
      content: workflows,
    })
  }
  export function openWorkflow(workflowId: string) {
    panel.tab = 'workflows'
    panel.workflowId = workflowId
    activeLayer = stack.open({
      title: $t('workflows.title'),
      subtitle: sessionChatTitle(session, $t),
      content: workflows,
    })
  }
  async function quoteWorkflow(workflow: WorkflowReference): Promise<void> {
    createWorkflowReferenceDraft(device.id, `session:${session.session_id}`).add(workflow)
    await tick()
    document.querySelector<HTMLElement>('[data-chat-shortcut-focus-target="true"]')?.focus()
  }
  onMount(() => {
    if (!fromList && panel.mobileEntry?.sessionId === session.session_id) {
      const { tab } = panel.mobileEntry
      panel.mobileEntry = undefined
      openWorkspace(tab)
    }
  })
  onDestroy(() => {
    if (!isMobileShell() && stack.layers.some((l) => l.id === activeLayer) && !panel.open) panel.toggle()
  })

  const statuses = device.workspaceQueries.createWorkspaceGitStatusesStore()
  const status = $derived(session.workspace_id ? $statuses[session.workspace_id] : undefined)
  let file = $state.raw<FilePreviewTarget>()
  function remember(target: FilePreviewTarget) {
    panel.file.entry = target
    recent.current = withSessionRecentFile(recent.current, { path: target.path, sessionId: target.sessionId })
  }
  export function openFile(target: FilePreviewTarget) {
    remember(target)
    file = target
    panel.tab = 'files'
    const id = stack.open({ title: target.inspection?.kind === 'directory' ? $t('files.folderPreview') : target.path, content: preview, dismiss: () => panel.closeFile() })
    if (!stack.layers.some((l) => l.id === activeLayer)) activeLayer = id
  }
  function openPanel(tab: string, params: URLSearchParams) {
    const path = params.get('file')
    if (tab === 'files' && path) openFile({ device, sessionId: session.session_id, path })
    else if (tab === 'files' || tab === 'git') openWorkspace(tab)
    else if (tab === 'workflows') {
      const id = params.get('workflow')
      if (id) openWorkflow(id)
      else openWorkflows()
    }
  }
</script>
{#if !fromList}<MobilePanelEntry open={openPanel} botId={session.ownership?.bot_id} />{/if}

{#snippet preview()}{#if file}<MobileFilePreviewScreen target={file} {remember} restore={target => panel.file.entry = target} />{/if}{/snippet}
{#snippet files()}<MobileSessionFilesScreen
    {recent}
    sessionId={session.session_id}
    onopen={(entry) => openFile({ device, ...entry })}
  />{/snippet}
{#snippet git()}{#if session.workspace_id}<MobileSessionGitScreen
      {device}
      workspaceId={session.workspace_id}
    />{:else}<p>{$t('git.noWorkspaceDescription')}</p>{/if}{/snippet}
{#snippet workflows()}<MobileWorkflowScreen target={{
    kind: 'session',
    sessionId: session.session_id,
    workflowId: panel.workflowId ?? sessionWorkflow.data?.agent_node?.workflow_id ?? null,
    currentSessionNodeId: sessionWorkflow.data?.agent_node?.node_id ?? null,
  }} onquote={quoteWorkflow} />{/snippet}
<Sheet.Root bind:open>
  <BottomSheet dismiss={() => (open = false)} aria-describedby={undefined}>
    <Sheet.Title class="truncate pr-12 text-lg font-semibold">{sessionChatTitle(session, $t)}</Sheet.Title>
    <p class="flex items-center gap-1.5 pb-2 text-xs text-muted-foreground">
      <SessionStateDot state={session.state} />
      <span class="truncate">{clientSessionLabel(session)} · {session.workspace}</span>
    </p>
    <div class="overflow-auto">
      {#if !fromList}<MobileDeviceMenuItems />{/if}
      <MobileSessionActionItems
        {session}
        fileCount={sessionRecentFiles(recent.current, session.session_id).length}
        gitSummary={`${status?.branch ?? ''} ${status?.state === 'observed' && !status.clean ? $t('git.dirty') : ''}`.trim()}
        openFiles={() => openWorkspace('files')}
        openGit={() => openWorkspace('git')}
        openWorkflows={sessionWorkflow.data?.has_related_workflows ? openWorkflows : undefined}
        newSession={() => void navigate('/chat', { workspace: session.workspace_id })}
        {rename}
        {pin}
        {archive}
        {compact}
        {exit}
        {compacting}
      >
        {#snippet item(action, children)}
          <button class="mobile-row disabled:opacity-50" class:text-destructive={action.destructive} disabled={action.disabled} onclick={() => stack.back(action.select)}>
            {@render children()}
          </button>
        {/snippet}
      </MobileSessionActionItems>
    </div></BottomSheet
  ></Sheet.Root
>
