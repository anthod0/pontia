<script lang="ts">
  import {page} from '$app/state'
  import { PanelFile } from '../../../components/chat/panelFile.svelte'
  import { linkedPreview } from '$lib/sidePanelQuery'
  import { createGitWorkspace } from '$lib/botGitWorkspace'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import { tryUseCowork } from '../../../features/cowork/context'
  import TeamMessagesShortcut from '../../../features/cowork/TeamMessagesShortcut.svelte'
  import TeamMessagesTab from '../../../features/cowork/TeamMessagesTab.svelte'
  import { createInputHistory } from '../../../features/chat/inputHistory'
  import { navigateReplyHistory } from '../../../features/chat/replyInputHistory'
  import SidePanelHeader from '$lib/components/ui/overlay/SidePanelHeader.svelte'
  import SidePanelTab from '$lib/components/ui/overlay/SidePanelTab.svelte'
  import SidePanel from '$lib/components/ui/overlay/SidePanel.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { onMount, untrack, tick, type Snippet } from 'svelte'
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import BotBookmarks from '../../../components/bots/BotBookmarks.svelte'
  import ListChecksIcon from 'phosphor-svelte/lib/ListChecksIcon'
  import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon'
  import { Badge } from '$lib/components/ui/badge/index.js'
  import { useTopBarAction } from '../../../components/layout/topBarAction'
  import GlobeIcon from 'phosphor-svelte/lib/GlobeIcon'
  import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon'
  import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon'
  import QuotesIcon from 'phosphor-svelte/lib/QuotesIcon'
  import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon'
  import FlowArrowIcon from 'phosphor-svelte/lib/FlowArrowIcon'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import * as Tabs from '$lib/components/ui/tabs/index.js'
  import { t } from '$lib/i18n'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { entryQuote, todoSummary, type BotQuote } from '$lib/botQuote'
  import type { Bot, BotMessage, BotSearchType } from '../../../api/types'
  import type { WorkflowReference } from '../../../features/workflows/reference'
  import { useDeviceRuntime } from '../../../device/context'
  import type { LocalhostPreviewTarget } from '$lib/localhostPreview'
  import type { FilePreviewTarget } from '../../../components/chat/filePreviewContext'
  import LocalhostPreviewPanel from '../../../components/chat/LocalhostPreviewPanel.svelte'
  import FilePreviewPanel from '../../../components/chat/FilePreviewPanel.svelte'
  import FilePreviewResizer from '../../../components/chat/FilePreviewResizer.svelte'
  import {botTodosQuery} from '../../../features/bots/botTodos.svelte'
  import BotTodoScope from '../../../components/bots/BotTodoScope.svelte'
  import {openBotView} from '../../../features/bots/topicRoute'
  import BotTopicTag from '../../../components/bots/BotTopicTag.svelte'
  import TodoViews from '../../../components/bots/TodoViews.svelte'
  import BotAvatar from '../../../components/bots/BotAvatar.svelte'
  import BotMessageSearch from '../../../components/bots/BotMessageSearch.svelte'
  import BotGitTab from '../../../components/bots/BotGitTab.svelte'
  import BotContextList from '../../../components/bots/BotContextList.svelte'
  import RecentFileList from '../../../components/chat/files/RecentFileList.svelte'
  import RecentPreviewList from '../../../components/chat/preview/RecentPreviewList.svelte'
  import { createRecentFiles, withRecentFile } from '$lib/botRecentFiles'
  import { withRecentPreview } from '$lib/recentPreviews'
  import { botPanelTabs, type PanelTab } from '$lib/botPanelTab'
  import { SidePanelRoute } from '$lib/sidePanelRoute.svelte'
  import * as PromptInput from '$lib/components/ai-elements/prompt-input/index.js'
  import { promptValueAfterEnter } from '$lib/promptEnterBehavior'
  import { registerShortcut } from '$lib/shortcuts/dispatch'
  import { adjacentValue } from '$lib/shortcuts/sessionNavigation'
  import WorkflowPanel from '../../../features/workflows/WorkflowPanel.svelte'
  import { navigate } from '$lib/navigation'
  import { activeWorkflowCount } from '../../../features/workflows/model'
  import { botWorkflowsQuery } from '../../../features/workflows/queries'

  let { bot, count, fileLinkSession, onjump, onquote, onworkflowquote, onreply, onbookmarkchange, ontodochange }: {
    bot: Bot
    count: number
    /** The Session that reads the Bot's shared files and resolves their relative links. */
    fileLinkSession: { session_id: string; workspace: string | null } | null
    onbookmarkchange: (id: string, marked: boolean, undo?: boolean) => Promise<void>
    ontodochange: (id: string, open: boolean) => void
    /** Scrolls to a message; `path` names its shared file to highlight. */
    onjump: (id: string, path?: string | null) => Promise<void>
    onquote: (quote: BotQuote) => Promise<void>
    onworkflowquote: (workflow: WorkflowReference) => Promise<void>
    /** Sends `text` quoting `quote`; `retry` resubmits the reply box and returns false when it cannot. */
    onreply: (quote: BotQuote, text: string, retry: () => boolean) => Promise<boolean>
  } = $props()
  const fileSessionId = $derived(fileLinkSession?.session_id ?? null)
  const action = useTopBarAction()
  onMount(() => {
    action?.set(sidebarButton)
    return () => action?.set(null)
  })
  const device = useDeviceRuntime()
  const savedWorkspace = createGitWorkspace(device.id, untrack(() => bot.bot_id))
  let workspace = $state<string | null>(savedWorkspace.current)
  // The Bot chat page's URL says whether the panel is open and on which tab.
  const panel = new SidePanelRoute<PanelTab>(botPanelTabs, 'todo', () => ({
    file: file.current?.path, fileSession: file.current?.sessionId, preview: preview?.rawHref, workflow: selectedWorkflowId, workspace, context: selected,
  }))
  const cowork = tryUseCowork()
  const showTeam = $derived(cowork?.enabled && cowork.summary.hasTeams)
  let teamTrigger = $state<HTMLButtonElement | null>(null)
  const activeTab = $derived(panel.tab === 'team' && !showTeam ? 'todo' : panel.tab)
  $effect(() => {
    if (activeTab === 'team') teamTrigger?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' })
  })

  registerShortcut('switchBotPanelTab', event => {
    const next = adjacentValue(botPanelTabs.filter(tab => tab !== 'team' || showTeam), activeTab, event.shiftKey ? -1 : 1) as PanelTab
    void panel.show(next)
  })
  let preview = $state.raw<LocalhostPreviewTarget | null>(null)
  const file = new PanelFile()
  // The panel lives as long as its Bot chat page, which is recreated for another Bot.
  // svelte-ignore state_referenced_locally
  const recentFiles = createRecentFiles(device.id, bot.bot_id)
  const recentPreviews = device.recentPreviews
  let selected = $state<string | null>(null)
  let searchText = $state('')
  let searchFilter = $state<BotSearchType>('all')
  let searchSelected = $state<string | null>(null)
  const context = createQuery(() => ({
    queryKey: ['bot-message-context', bot.bot_id, selected],
    queryFn: ({ signal }) => device.api.getBotMessageContext(bot.bot_id, selected!, signal),
    enabled: panel.open && panel.tab === 'context' && selected !== null,
  }), () => device.queryClient)
  const topicId=$derived(page.url.searchParams.get('topic'))
  let todoScope=$derived(topicId)
  async function jumpTodo(item:BotMessage){
    if(topicId && item.topics?.some(topic=>topic.id===topicId)){
      await closeOverlay()
      await openBotView(bot.bot_id,{topic:topicId,message:item.id})
    }else await jump(item.id)
  }
  const todos = createQuery(() => ({
    ...botTodosQuery(device,bot.bot_id,todoScope),
    enabled: panel.open && activeTab === 'todo',
    staleTime: 0,
  }), () => device.queryClient)
  const workflows = createQuery(() => ({
    ...botWorkflowsQuery(device, bot.bot_id),
  }), () => device.queryClient)
  let selectedWorkflowId = $state<string | null>(null)
  const activeWorkflows = $derived(activeWorkflowCount(workflows.data))
  const sidebarBadgeCount = $derived(count + activeWorkflows)

  export function openPreview(target: LocalhostPreviewTarget) {
    preview = { ...target }
    recentPreviews.current = withRecentPreview(recentPreviews.current, target)
    void panel.show('preview')
  }

  export function openFile(target: FilePreviewTarget) {
    file.entry = target
    recentFiles.current = withRecentFile(recentFiles.current, { sessionId: target.sessionId, path: target.path })
    void panel.show('files')
  }

  export function viewContext(id: string) {
    selected = id
    void panel.show('context')
  }

  export function viewTodos() {
    void panel.show('todo')
  }

  export function viewWorkflow(workflowId: string) {
    selectedWorkflowId = workflowId
    void panel.show('workflows')
  }

  function openWorkflowSession(sessionId: string): void {
    void navigate(`/chat/${encodeURIComponent(sessionId)}`, undefined, { preserveSidePanel: true })
  }

  async function closeOverlay() {
    if (!panel.wide && panel.open) {
      await panel.close()
      await tick()
    }
  }

  async function jump(id: string, path: string | null = null) {
    await closeOverlay()
    await onjump(id, path)
  }

  function jumpToResult(id: string, path: string | null) {
    searchSelected = id
    void jump(id, path)
  }

  async function quoteTodo(message: BotMessage) {
    await closeOverlay()
    await onquote(entryQuote(message)!)
  }

  async function quoteWorkflow(workflow: WorkflowReference) {
    await closeOverlay()
    await onworkflowquote(workflow)
  }

  // One todo at a time has its reply box open; it stays open while sending so a failure keeps the text.
  type Reply = { message: BotMessage; text: string; sending: boolean; history: ReturnType<typeof createInputHistory> }
  let reply = $state<Reply | null>(null)

  function toggleReply(message: BotMessage) {
    if (reply?.sending) return
    reply = reply?.message.id === message.id ? null : { message, text: '', sending: false, history: createInputHistory(device.id, 'reply:' + message.id) }
  }

  function closeReply() {
    if (!reply || reply.sending) return
    const id = reply.message.id
    document.getElementById(`bot-todo-reply-${id}`)?.focus()
    reply = null
  }

  // Retrying from the error toast resends the reply that failed, and only while its box is still open.
  function submitReply(current: Reply): boolean {
    if (reply !== current || current.sending || !current.text.trim()) return false
    current.sending = true
    void onreply(entryQuote(current.message)!, current.text, () => submitReply(current)).then(sent => {
      current.sending = false
      if (sent) {
        current.history.sent(current.text)
        current.text = ''
        closeReply()
      }
    })
    return true
  }

  function replyKeydown(event: KeyboardEvent, current: Reply) {
    const recalled = navigateReplyHistory(event, current.history)
    if (recalled !== undefined) { current.text = recalled; return }
    if (event.isComposing || event.keyCode === 229) return
    if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      closeReply()
      return
    }
    // Alt+Enter sends too, as in the chat input.
    if (event.key !== 'Enter' || event.shiftKey || event.ctrlKey || event.metaKey || current.sending) return
    event.preventDefault()
    const next = event.altKey ? null : promptValueAfterEnter(current.text)
    if (next !== null) current.text = next
    else submitReply(current)
  }
  panel.sync((tab, params) => {
    if (tab === 'files') {
      file.restore(device, params.get('file'), params.get('fileSession'))
    } else if (tab === 'preview') preview = linkedPreview(params, preview)
    else if (tab === 'context') selected = params.get('context')
    else if (tab === 'git') workspace = params.get('workspace')
    else if (tab === 'workflows') selectedWorkflowId = params.get('workflow')
  }, id => void onjump(id))
</script>

{#if showTeam}<TeamMessagesShortcut open={() => void panel.show('team')} />{/if}

{#snippet sidebarButton()}
  <Button variant="ghost" size="icon-circle" class={['pointer-events-auto mr-3 relative size-8 p-0 ring-1 ring-foreground/10', panel.open ? 'bg-muted text-heading' : 'bg-popover']}
    aria-label={activeWorkflows > 0 ? $t('workflows.sidebarWithActiveItems', { count: sidebarBadgeCount }) : count > 0 ? $t('bots.sidebarWithTodos', { count }) : $t('nav.sidebar')} title={$t('nav.sidebar')} aria-pressed={panel.open} onclick={() => { void (panel.open ? panel.close() : panel.show()) }}>
    {#if panel.open}<CaretRightIcon class="size-4" />{:else}<CaretLeftIcon class="size-4" />{/if}{#if sidebarBadgeCount > 0}<Badge class="pointer-events-none absolute -top-1 -right-1 h-4 min-w-4 rounded-chip px-1 text-10 text-white tabular-nums">{sidebarBadgeCount > 99 ? '99+' : sidebarBadgeCount}</Badge>{/if}
  </Button>
{/snippet}

{#snippet empty(files: boolean)}
  <Empty.Root class="min-h-0 p-8">
    <Empty.Header>
      <Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground">
        {#if files}<FileTextIcon class="size-6" />{:else}<TreeStructureIcon class="size-6" />{/if}
      </Empty.Media>
      <Empty.Title>{$t(files ? 'files.noneOpen' : 'bots.noSelection')}</Empty.Title>
      {#if !files}<Empty.Description>{$t('bots.noSelectionHint')}</Empty.Description>{/if}
    </Empty.Header>
  </Empty.Root>
{/snippet}

{#snippet todoCard(message: BotMessage)}
  <li class="rounded-item border bg-background p-3">
    {#each message.topics ?? [] as topic}<BotTopicTag {topic} botId={bot.bot_id} message={message.id}/>{/each}
    <button type="button" class="block w-full rounded-item text-left outline-none focus-visible:ring-2 focus-visible:ring-ring" onclick={() => jumpTodo(message)}>
      <span class="mb-1 flex items-center gap-1.5 text-xs text-muted-foreground">
        {#if message.kind === 'user_input'}{$t('bots.you')}{:else}<BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-4" />{bot.name}{/if}
        <MessageTime value={message.created_at} class="px-0" />
      </span>
      <span class="line-clamp-3 text-13 leading-5 [overflow-wrap:anywhere]">{todoSummary(message)}</span>
    </button>
    <div class="mt-2 flex items-center gap-1 touch-target:flex-wrap touch-target:gap-2 touch-target:[&>button]:min-h-11 touch-target:[&>button]:min-w-11">
      <Button variant="ghost" size="xs" onclick={() => viewContext(message.id)}><TreeStructureIcon />{$t('bots.context')}</Button>
      <Button variant="ghost" size="xs" class="ml-auto" onclick={() => ontodochange(message.id, false)}><EyeSlashIcon />{$t('bots.cancelTodo')}</Button>
      <Button variant="ghost" size="xs" onclick={() => quoteTodo(message)}><QuotesIcon />{$t('bots.quote')}</Button>
      <Button id="bot-todo-reply-{message.id}" variant="outline" size="xs" aria-expanded={reply?.message.id === message.id} aria-controls="bot-todo-reply-box-{message.id}" onclick={() => toggleReply(message)}><ArrowBendUpLeftIcon />{$t('bots.reply')}</Button>
    </div>
    {#if reply?.message.id === message.id}
      {@const current = reply}
      <PromptInput.Root id="bot-todo-reply-box-{message.id}" class="mt-2 p-3" aria-label={$t('bots.reply')} onSubmit={() => submitReply(current)}>
        <PromptInput.Textarea {@attach node => node.focus()} bind:value={current.text} placeholder={$t('bots.message')} aria-label={$t('bots.message')} readonly={current.sending} onblur={() => current?.history.blur(current.text)} onkeydown={(event: KeyboardEvent) => replyKeydown(event, current)} class="p-0 text-13" />
        <PromptInput.Toolbar class="justify-end gap-1 px-0 pt-2 pb-0">
          <Button variant="ghost" size="xs" disabled={current.sending} onclick={closeReply}>{$t('common.cancel')}</Button>
          <PromptInput.Submit class="h-6 touch-target:min-h-11 gap-1 px-2.5 text-xs" busy={current.sending} disabled={!current.text.trim()} />
        </PromptInput.Toolbar>
      </PromptInput.Root>
    {/if}
  </li>
{/snippet}

{#snippet panelContent(fullscreen: boolean, fullscreenButton: Snippet)}
  {#if !fullscreen}<FilePreviewResizer />{/if}
  <Tabs.Root bind:value={() => activeTab, next => { panel.tab = next as PanelTab }} class="min-h-0 flex-1 gap-0">
    <SidePanelHeader>
      <SidePanelTab value="files" icon={FileTextIcon} label={$t('files.title')} />
      <SidePanelTab value="preview" icon={GlobeIcon} label={$t('preview.title')} />
      <SidePanelTab value="context" icon={TreeStructureIcon} label={$t('bots.context')} />
      <SidePanelTab value="todo" icon={ListChecksIcon} label={$t('bots.todos')} {count} detail={$t('interaction.count', { n: count })} />
      <SidePanelTab value="bookmarks" icon={BookmarkSimpleIcon} label={$t('bots.bookmarks')} />
      <SidePanelTab value="workflows" icon={FlowArrowIcon} label={$t('workflows.title')} count={activeWorkflows} detail={$t('workflows.activeCount', { count: activeWorkflows })} onclick={() => { if (panel.tab === 'workflows') selectedWorkflowId = null }} />
      <SidePanelTab value="search" icon={MagnifyingGlassIcon} label={$t('bots.searchTab')} />
      <SidePanelTab value="git" icon={GitBranchIcon} label={$t('git.title')} />
      {#if cowork && showTeam}
        <SidePanelTab value="team" icon={UsersThreeIcon} label={$t('nav.teamMessages')} bind:ref={teamTrigger} count={cowork.summary.totalPendingCount} detail={$t('nav.pendingMessagesCount', { count: cowork.summary.totalPendingCount })} />
      {/if}
      {#snippet actions()}
        {@render fullscreenButton()}
        <Button variant="ghost" size="icon-circle-sm" class="p-0 max-lg:size-11 pointer-coarse:size-11" aria-label={$t('common.close')} title={$t('common.close')} onclick={() => panel.close()}><CaretRightIcon /></Button>
      {/snippet}
    </SidePanelHeader>
    <Tabs.Content value="preview" class="flex min-h-0 flex-col">
      {#if preview}
        <LocalhostPreviewPanel bind:target={preview} access={device.access} onopen={openPreview} onclose={() => { preview = null }} />
      {:else if recentPreviews.current.length}
        <RecentPreviewList previews={recentPreviews.current} onopen={openPreview} onclear={() => { recentPreviews.current = [] }} />
      {:else}
        <LocalhostPreviewPanel target={null} access={device.access} />
      {/if}
    </Tabs.Content>
    <Tabs.Content value="files" class="flex min-h-0 flex-col">
      {#if file.current}
        {#key file.entry}<FilePreviewPanel target={file.current} onselect={target => file.current = target} onclose={() => { file.entry = null }} />{/key}
      {:else if recentFiles.current.length}
        <RecentFileList files={recentFiles.current} onopen={recent => openFile({ device, ...recent })} onclear={() => { recentFiles.current = [] }} />
      {:else}
        {@render empty(true)}
      {/if}
    </Tabs.Content>
    <Tabs.Content value="context" class="flex min-h-0 flex-col">
      {#if !selected}
        {@render empty(false)}
      {:else}
        <BotContextList
          {bot}
          {selected}
          messages={context.data?.messages}
          truncated={context.data?.truncated}
          error={context.error}
          {fullscreen}
          {fileLinkSession}
          onretry={() => void context.refetch()}
          onjump={jump}
        />
      {/if}
    </Tabs.Content>
    <Tabs.Content value="search" class="flex min-h-0 flex-col">
      <BotMessageSearch {bot} active={panel.open && panel.tab === 'search'} bind:text={searchText} bind:filter={searchFilter} {fileSessionId} selected={searchSelected} onselect={jumpToResult} />
    </Tabs.Content>
    <Tabs.Content value="git" class="flex min-h-0 flex-col">
      {#if panel.tab === 'git'}<BotGitTab workspaceId={workspace} onchoose={id => { savedWorkspace.current = workspace = id }} />{/if}
    </Tabs.Content>
    <Tabs.Content value="workflows" class="flex min-h-0 flex-col">
      <WorkflowPanel {device} items={workflows.data} listLoading={workflows.isPending} listError={workflows.error} active={panel.open && panel.tab === 'workflows'} bind:selectedId={selectedWorkflowId} onretry={() => void workflows.refetch()} onopensession={openWorkflowSession} onquote={quoteWorkflow} />
    </Tabs.Content>
    <Tabs.Content value="bookmarks" class="min-h-0 overflow-auto p-3">
      <BotBookmarks {bot} {topicId} onjump={jumpTodo} onchange={onbookmarkchange} />
    </Tabs.Content>
    <Tabs.Content value="todo" class="flex min-h-0 flex-col">
      <div class="min-h-0 flex-1 overflow-auto overscroll-contain p-3">
        {#snippet scope()}{#if topicId}<BotTodoScope {topicId} bind:scope={todoScope}/>{/if}{/snippet}
        {#if todos.isError || !todos.data}{@render scope()}{/if}
        {#if todos.isError}
          <div role="alert" class="text-sm">{todos.error.message} <Button variant="ghost" size="xs" onclick={() => todos.refetch()}>{$t('common.retry')}</Button></div>
        {:else if todos.data}
          {@const data = todos.data}
          <TodoViews scope={topicId ? scope : undefined} count={data.open.length} groups={[{ bot, items: data.recently_resolved }]}
            onjump={(_, item) => jumpTodo(item)} oncontext={(_, item) => viewContext(item.id)}
            onreopen={(_, item) => ontodochange(item.id, true)}>
            {#snippet pending()}
              {#if data.open.length}
                <ul class="space-y-2">
                  {#each data.open as message (message.id)}
                    {@render todoCard(message)}
                  {/each}
                </ul>
              {:else}
                <Empty.Root class="min-h-0 p-6"><Empty.Header>
                  <Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><CheckCircleIcon class="size-6" /></Empty.Media>
                  <Empty.Title>{$t('bots.noTodos')}</Empty.Title>
                </Empty.Header></Empty.Root>
              {/if}
            {/snippet}
          </TodoViews>
        {:else}
          <p role="status" class="text-sm text-muted-foreground">{$t('common.loading')}</p>
        {/if}
      </div>
    </Tabs.Content>
    {#if showTeam}
      <Tabs.Content value="team" class="flex min-h-0 flex-col">
        <TeamMessagesTab currentDeviceId={device.id} currentBotId={bot.bot_id} />
      </Tabs.Content>
    {/if}
  </Tabs.Root>
{/snippet}

<SidePanel open={panel.open} close={() => panel.close()} data-bot-chat-panel aria-label={$t('nav.sidebar')} children={panelContent} />
