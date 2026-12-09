<script lang="ts">
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import { tryUseCowork } from '../../../features/cowork/context'
  import TeamMessagesShortcut from '../../../features/cowork/TeamMessagesShortcut.svelte'
  import TeamMessagesTab from '../../../features/cowork/TeamMessagesTab.svelte'
  import { untrack } from 'svelte'
  import { tick, type Snippet } from 'svelte'
  import SidePanelHeader from '$lib/components/ui/overlay/SidePanelHeader.svelte'
  import SidePanelTab from '$lib/components/ui/overlay/SidePanelTab.svelte'
  import SidePanel from '$lib/components/ui/overlay/SidePanel.svelte'
  import { t } from '$lib/i18n'
  import GlobeIcon from 'phosphor-svelte/lib/GlobeIcon'
  import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon'
  import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import * as Tabs from '$lib/components/ui/tabs/index.js'
  import { sessionRecentFiles, withoutSessionRecentFiles } from '$lib/sessionRecentFiles'
  import LocalhostPreviewPanel from '../LocalhostPreviewPanel.svelte'
  import FilePreviewPanel from '../FilePreviewPanel.svelte'
  import FilePreviewResizer from '../FilePreviewResizer.svelte'
  import RecentFileList from '../files/RecentFileList.svelte'
  import RecentPreviewList from '../preview/RecentPreviewList.svelte'
  import GitPanel from '../git/GitPanel.svelte'
  import type { SessionPanel, SessionPanelSource, SessionPanelTab } from './sessionPanelContext.svelte'
  import WorkflowPanel from '../../../features/workflows/WorkflowPanel.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { navigate } from '$lib/navigation'
  import { activeWorkflowCount } from '../../../features/workflows/model'
  import type { WorkflowReference } from '../../../features/workflows/reference'
  import { createWorkflowReferenceDraft } from '../../../features/workflows/referenceDraft.svelte'

  let { panel, source }: { panel: SessionPanel; source: SessionPanelSource } = $props()

  const cowork = tryUseCowork()
  const showTeam = $derived(cowork?.enabled && cowork.summary.hasTeams)
  let teamTrigger = $state<HTMLButtonElement | null>(null)
  const activeTab = $derived(panel.tab === 'team' && !showTeam ? 'files' : panel.tab)
  $effect(() => {
    if (activeTab === 'team') teamTrigger?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' })
  })

  // The panel is recreated for each device.
  // svelte-ignore state_referenced_locally
  const device = source.device
  // svelte-ignore state_referenced_locally
  const recentFiles = panel.recentFiles(device)
  const recentPreviews = device.recentPreviews
  const sessionFiles = $derived(sessionRecentFiles(recentFiles.current, source.sessionId))
  let element = $state<HTMLElement | null>(null)
  let git = $state<GitPanel>()
  const workflows = createQuery(() => ({
    queryKey: ['workflows', device.id, 'session', source.sessionId],
    queryFn: ({ signal }) => device.api.listWorkflows({ sessionId: source.sessionId }, signal),
  }), () => device.queryClient)
  const sessionWorkflow = createQuery(() => ({
    queryKey: ['session-workflow', device.id, source.sessionId],
    queryFn: ({ signal }) => device.api.getSessionWorkflow(source.sessionId, signal),
  }), () => device.queryClient)
  const showWorkflows = $derived(sessionWorkflow.data?.has_related_workflows === true)
  const activeWorkflows = $derived(activeWorkflowCount(workflows.data))

  $effect(() => {
    const agentNode = sessionWorkflow.data?.agent_node
    if (agentNode && !untrack(() => panel.workflowId)) panel.workflowId = agentNode.workflow_id
  })

  function openWorkflowSession(sessionId: string): void {
    void navigate(`/chat/${encodeURIComponent(sessionId)}`, undefined, { preserveSidePanel: true })
  }

  async function quoteWorkflow(workflow: WorkflowReference): Promise<void> {
    if (!panel.wide) await panel.close()
    createWorkflowReferenceDraft(device.id, `session:${source.sessionId}`).add(workflow)
    await tick()
    document.querySelector<HTMLElement>('[data-chat-shortcut-focus-target="true"]')?.focus()
  }

  // Opening the panel by hand moves focus into it, so the keyboard works there right away.
  $effect(() => {
    if (!panel.focusPending || !element) return
    panel.focusPending = false
    element.focus()
  })
</script>

{#if showTeam}<TeamMessagesShortcut open={() => panel.openTeamMessages()} />{/if}

{#snippet panelContent(fullscreen: boolean, fullscreenButton: Snippet)}
  {#if !fullscreen}<FilePreviewResizer />{/if}
  <Tabs.Root bind:value={() => activeTab, next => { panel.tab = next as SessionPanelTab }} class="min-h-0 flex-1 gap-0">
    <SidePanelHeader>
      <SidePanelTab value="files" icon={FileTextIcon} label={$t('files.title')} />
      <SidePanelTab value="preview" icon={GlobeIcon} label={$t('preview.title')} />
      <SidePanelTab value="git" icon={GitBranchIcon} label={$t('git.title')} />
      {#if showWorkflows}
        <SidePanelTab value="workflows" icon={TreeStructureIcon} label={$t('workflows.title')} count={activeWorkflows} detail={$t('workflows.activeCount', { count: activeWorkflows })} onclick={() => { if (panel.tab === 'workflows') panel.workflowId = null }} />
      {/if}
      {#if cowork && showTeam}
        <SidePanelTab value="team" icon={UsersThreeIcon} label={$t('nav.teamMessages')} bind:ref={teamTrigger} count={cowork.summary.totalPendingCount} detail={$t('nav.pendingMessagesCount', { count: cowork.summary.totalPendingCount })} />
      {/if}
      {#snippet actions()}
        {@render fullscreenButton()}
        <Button variant="ghost" size="icon-circle-sm" class="p-0 max-lg:size-11" aria-label={$t('common.close')} title={$t('common.close')} onclick={() => panel.close()}><CaretRightIcon class="size-4 max-lg:size-5" /></Button>
      {/snippet}
    </SidePanelHeader>
    <Tabs.Content value="preview" class="flex min-h-0 flex-col">
      {#if panel.preview}
        <LocalhostPreviewPanel bind:target={panel.preview} access={device.access} onopen={target => panel.openPreview(target)} onclose={() => { panel.preview = null }} />
      {:else if recentPreviews.current.length}
        <RecentPreviewList previews={recentPreviews.current} onopen={target => panel.openPreview(target)} onclear={() => { recentPreviews.current = [] }} />
      {:else}
        <LocalhostPreviewPanel target={null} access={device.access} />
      {/if}
    </Tabs.Content>
    <Tabs.Content value="files" class="flex min-h-0 flex-col">
      {#if panel.file.current}
        {#key panel.file.entry}<FilePreviewPanel target={panel.file.current} onselect={target => panel.file.current = target} onclose={() => panel.closeFile()} />{/key}
      {:else if sessionFiles.length}
        <RecentFileList files={sessionFiles} onopen={file => panel.openFile({ device, ...file })}
          onclear={() => { recentFiles.current = withoutSessionRecentFiles(recentFiles.current, source.sessionId) }} />
      {:else}
        <Empty.Root class="min-h-0 p-8">
          <Empty.Header>
            <Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><FileTextIcon class="size-6" /></Empty.Media>
            <Empty.Title>{$t('files.noneOpen')}</Empty.Title>
            <Empty.Description>{$t('files.noneOpenDescription')}</Empty.Description>
          </Empty.Header>
        </Empty.Root>
      {/if}
    </Tabs.Content>
    <Tabs.Content value="git" class="flex min-h-0 flex-col">
      <!-- Git is read only while the tab shows. -->
      {#if panel.tab === 'git' && source.workspaceId}
        {#key source.workspaceId}
          <GitPanel bind:this={git} {device} workspaceId={source.workspaceId} git={panel.git} />
        {/key}
      {:else if !source.workspaceId}
        <Empty.Root class="min-h-0 p-8">
          <Empty.Header>
            <Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><FolderIcon class="size-6" /></Empty.Media>
            <Empty.Title>{$t('workspaces.noWorkspace')}</Empty.Title>
            <Empty.Description>{$t('git.noWorkspaceDescription')}</Empty.Description>
          </Empty.Header>
        </Empty.Root>
      {/if}
    </Tabs.Content>
    <Tabs.Content value="workflows" class="flex min-h-0 flex-col">
      <WorkflowPanel {device} items={workflows.data} listLoading={workflows.isPending} listError={workflows.error} active={panel.open && panel.tab === 'workflows'} currentSessionId={source.sessionId} currentSessionNodeId={sessionWorkflow.data?.agent_node?.node_id} bind:selectedId={panel.workflowId} onretry={() => void workflows.refetch()} onopensession={openWorkflowSession} onquote={quoteWorkflow} />
    </Tabs.Content>
    {#if showTeam}
      <Tabs.Content value="team" class="flex min-h-0 flex-col">
        <TeamMessagesTab currentDeviceId={device.id} currentBotId={source.botId} />
      </Tabs.Content>
    {/if}
  </Tabs.Root>
{/snippet}

<SidePanel open={panel.open} close={() => panel.close()} bind:ref={element} tabindex={-1} data-session-panel aria-label={$t('nav.sidebar')} onkeydown={(event) => git?.keydown(event)} children={panelContent} />
