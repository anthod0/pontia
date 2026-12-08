<script lang="ts">
  import BotTopicActions from '../../../components/bots/BotTopicActions.svelte'
  import * as Sheet from '$lib/components/ui/sheet'
  import MobileBotSheet from './MobileBotSheet.svelte'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import BotNewTopicButton from '../../../components/bots/BotNewTopicButton.svelte'
  import BotTopicList from '../../../components/bots/BotTopicList.svelte'
  import { openBotView } from '../../../features/bots/topicRoute'
  import type { BotMessage, BotTopicFilter } from '../../../api/types'
  import MobilePanelEntry from '../../../shell/mobile/MobilePanelEntry.svelte'
  import { createGitWorkspace } from '$lib/botGitWorkspace'
  import { useMobileHeader } from '../../../shell/mobile/header'
  import { onMount, untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import BotComposerStatus from '../../../components/bots/BotComposerStatus.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { chromeMetrics } from '$lib/mobile/chromeMetrics'
  import { createRecentFiles, withRecentFile, type RecentFile } from '$lib/botRecentFiles'
  import { useDeviceRuntime } from '../../../device/context'
  import { provideFilePreviewNavigator, type FilePreviewTarget } from '../../../components/chat/filePreviewContext'
  import { isImagePath } from '$lib/downloads/localFilePath'
  import { attachedFile } from '$lib/attachmentBlocks'
  import SharedImageViewer from '../../../components/chat/SharedImageViewer.svelte'
  import FilePreviewPanel from '../../../components/chat/FilePreviewPanel.svelte'
  import BotArchivedTopicBar from '../../../components/bots/BotArchivedTopicBar.svelte'
  import BotConversation from '../../../components/bots/BotConversation.svelte'
  import { useDashboardHost } from '../../../device/hostContext'
  import MobileBotChatSkeleton from './MobileBotChatSkeleton.svelte'
  import MobileBotTitlePlaceholder from './MobileBotTitlePlaceholder.svelte'
  import BotAvatar from '../../../components/bots/BotAvatar.svelte'
  import ProfileHint from '../../../components/bots/ProfileHint.svelte'
  import BotQuoteChip from '../../../components/bots/BotQuoteChip.svelte'
  import type { BotChatController } from '../../../features/bots/botChat.svelte'
  import MobileMessageComposer from '../chat/MobileMessageComposer.svelte'
  import MobileBotMenuSheet from './MobileBotMenuSheet.svelte'
  import BotBookmarks from '../../../components/bots/BotBookmarks.svelte'
  import MobileBotTodoSheet from './MobileBotTodoSheet.svelte'
  import MobileBotContextSheet from './MobileBotContextSheet.svelte'
  import RecentFileList from '../../../components/chat/files/RecentFileList.svelte'
  import BotGitTab from '../../../components/bots/BotGitTab.svelte'
  import MobileBotSearchScreen from './MobileBotSearchScreen.svelte'
  import MobileWorkflowScreen from '../../../features/workflows/MobileWorkflowScreen.svelte'
  import ListChecksIcon from 'phosphor-svelte/lib/ListChecksIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import ClockIcon from 'phosphor-svelte/lib/ClockIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  let { chat }: { chat: BotChatController } = $props()
  const timeline = $derived(chat.timeline)
  const device = useDeviceRuntime()
  const host = useDashboardHost()
  const online = $derived(host.activeDevice?.state === 'online')
  const stack = useMobileStack()!
  const { title: heading, action } = useMobileHeader()
  const recent = createRecentFiles(
    device.id,
    untrack(() => chat.botId),
  )
  let file = $state.raw<FilePreviewTarget>()
  let image = $state.raw<RecentFile>()
  let imageOpen = $state(false)
  let dockHeight = $state(0)
  let menu = $state(false)
  let topicMenu = $state(false)
  let switcher = $state(false)
  let filter = $state<BotTopicFilter>('open')
  $effect(() => {
    if (chat.view.mode === 'list' && timeline.bot) {
      filter = chat.view.filter
      untrack(() => void openBotView(chat.botId, {}, true).then(() => switcher = true))
    }
  })
  function openSwitcher() {
    filter = chat.detail.topic?.status === 'archived' ? 'archived' : 'open'
    switcher = true
  }
  function openTopic(id?: string) {
    if ((id ?? null) !== chat.view.topic) void openBotView(chat.botId, {topic: id}, !!chat.view.topic)
  }
  function selectTopic(id?: string) {
    stack.back(() => openTopic(id))
  }
  function openMenu() {
    if (chat.view.topic) topicMenu = true
    else menu = true
  }
  let bookmarks = $state(false)
  let todos = $state(false)
  let context = $state(false)
  let contextId = $state('')
  let workflowId = $state<string | null>(null)
  function jump(id: string, path: string | null = null, showMissing = false) {
    if (stack.layers.length) stack.back(() => jump(id, path, showMissing))
    else void chat.jumpTo(id, path, showMissing)
  }
  function jumpFromList(item: BotMessage, showMissing = false) {
    const topic = chat.view.topic
    if (topic && item.topics?.some(t => t.id === topic))
      stack.back(() => void openBotView(chat.botId, {topic, message: item.id}))
    else jump(item.id, null, showMissing)
  }
  function viewContext(id: string) {
    contextId = id
    context = true
  }
  function openWorkflow(id: string) {
    workflowId = id
    stack.open({ title: $t('workflows.title'), content: workflows })
  }
  function remember({ sessionId, path }: RecentFile) {
    recent.current = withRecentFile(recent.current, { sessionId, path })
  }
  function openFile(target: FilePreviewTarget) {
    remember(target)
    if (isImagePath(target.path)) {
      image = target
      imageOpen = true
      return
    }
    file = target
    stack.open({ content: preview, title: target.path.split('/').at(-1) })
  }
  provideFilePreviewNavigator({ open: openFile, allSharedFiles: true, rememberImage: remember })
  function select(key: 'todos' | 'bookmarks' | 'search' | 'files' | 'git' | 'workflows') {
    if (key === 'bookmarks') {bookmarks = true; return}
    if (key === 'todos') {
      todos = true
      return
    }
    if (key === 'search') {
      stack.open({ title: $t('bots.search'), content: search })
      return
    }
    if (key === 'files') stack.open({ title: $t('files.title'), content: files })
    else if (key === 'git') stack.open({ title: $t('git.title'), content: git })
    else {
      workflowId = null
      stack.open({ title: $t('workflows.title'), content: workflows })
    }
  }
  onMount(() => {
    heading.set(title)
    action.set(headerActions)
    return () => {
      heading.set(null)
      action.set(null)
    }
  })
  let target = $state<string | null>(null)
  $effect(() => {
    if (target && timeline.bot) {
      const id = target
      target = null
      untrack(() => void chat.jumpTo(id))
    }
  })
  const savedWorkspace = createGitWorkspace(device.id, untrack(() => chat.botId))
  let workspace = $state<string | null>(savedWorkspace.current)
  function openPanel(tab: string, params: URLSearchParams) {
    if (tab === 'files') {
      const path = params.get('file'), sessionId = params.get('fileSession')
      if (path && sessionId) openFile({ device, sessionId, path })
      else select('files')
    } else if (tab === 'git') {
      workspace = params.get('workspace')
      select('git')
    } else if (tab === 'workflows') {
      const id = params.get('workflow')
      if (id) openWorkflow(id)
      else select('workflows')
    } else if (tab === 'context') viewContext(params.get('context') ?? '')
    else if (tab === 'bookmarks') select('bookmarks')
    else if (tab === 'todo') select('todos')
    else if (tab === 'search') select('search')
  }
</script>
<MobilePanelEntry botId={chat.botId} open={openPanel} onmessage={id => target = id} />
{#snippet chip()}
  {#if chat.quote}<BotQuoteChip quote={chat.quote} speaker={chat.quoteSpeaker(chat.quote)} image={chat.quoteImage(chat.quote)} onremove={() => chat.setQuote(null)} />{/if}
{/snippet}

{#snippet title()}
  {#if timeline.bot}<button
      class="mobile-glass flex min-h-11 min-w-0 items-center gap-2 rounded-chip px-3"
      disabled={!!chat.view.topic && !chat.detail.topic} aria-haspopup="dialog" aria-expanded={switcher} onclick={openSwitcher}
    >
      <BotAvatar class="size-6" shape={timeline.bot.avatar_shape} color={timeline.bot.avatar_color} />
      {#if chat.view.topic}
        <span class="flex min-w-0 flex-col text-left leading-[1.15]">
          <span class="flex items-center gap-1 text-[15px] font-semibold text-heading">
            <span class="truncate"># {chat.detail.topic?.title ?? $t('botTopics.topics')}</span>
            {#if chat.detail.topic?.status==='archived'}<ArchiveIcon class="size-3 shrink-0 text-muted-foreground"/>{:else if chat.detail.topic?.pinned}<PushPinIcon class="size-3 shrink-0 text-muted-foreground"/>{/if}
          </span>
          <span class="flex items-center gap-1 text-xs text-muted-foreground"><span class="truncate">{timeline.bot.name}</span><CaretDownIcon class="size-3 shrink-0"/></span>
        </span>
      {:else}
        <span class="truncate text-base font-semibold text-heading">{timeline.bot.name}</span><CaretDownIcon class="size-3.5 shrink-0 text-muted-foreground"/>
      {/if}
    </button>{:else if !timeline.refreshError}<MobileBotTitlePlaceholder />{/if}
{/snippet}
{#snippet headerActions()}
  <div class="flex items-center gap-2">
    {#if timeline.openTodoCount}
      <button
        class="mobile-icon mobile-glass relative"
        aria-label={`${$t('bots.todos')} · ${timeline.openTodoCount}`}
        onclick={() => (todos = true)}
      >
        <ListChecksIcon size={20} />
        <span class="absolute -right-1 -top-1 grid h-[18px] min-w-[18px] place-items-center rounded-chip bg-primary-solid px-1 text-11 font-semibold tabular-nums text-primary-foreground ring-2 ring-surface">{timeline.openTodoCount}</span>
      </button>
    {/if}
    <button class="mobile-icon mobile-glass" aria-label={$t(chat.view.topic ? 'botTopics.actions' : 'chat.actions')} disabled={!!chat.view.topic && !chat.detail.topic} onclick={openMenu}>
      <DotsThreeVerticalIcon />
    </button>
  </div>
{/snippet}
{#if imageOpen && image}
  <SharedImageViewer sessionId={image.sessionId} files={[attachedFile(image.path)]} bind:open={imageOpen} />
{/if}
{#snippet preview()}
  {#if file}
    <div class="flex h-full min-w-0 flex-col">
      <FilePreviewPanel target={file} onclose={() => stack.back()} />
    </div>
  {/if}
{/snippet}
{#snippet files()}
  <div class="mobile-bot-screen flex h-full flex-col">
    {#if recent.current.length}
      <RecentFileList
        files={recent.current}
        onopen={(item) => openFile({ device, ...item })}
        onclear={() => (recent.current = [])}
      />
    {:else}<p class="p-5 text-center text-muted-foreground">{$t('files.noneOpen')}</p>{/if}
  </div>
{/snippet}
{#snippet git()}
  <div class="mobile-bot-screen flex h-full flex-col"><BotGitTab workspaceId={workspace} onchoose={id => { savedWorkspace.current = workspace = id }} /></div>
{/snippet}
{#snippet workflows()}<MobileWorkflowScreen target={{ kind: 'bot', botId: chat.botId, workflowId }} onquote={chat.addWorkflowReference} />{/snippet}
{#snippet search()}{#if timeline.bot}<MobileBotSearchScreen bot={timeline.bot} fileSessionId={timeline.fileLinkSession?.session_id ?? null} onselect={jump} />{/if}{/snippet}
<section class="mobile-bot-chat relative flex h-full min-h-0 flex-col">
  {#if timeline.bot}
    <BotConversation mobile {chat} bottomInset={dockHeight} oncontext={viewContext} onworkflowopen={openWorkflow} ontodos={() => (todos = true)} />
    <MobileBotSheet bind:open={switcher} height="85dvh">
      {#snippet header()}
        <BotAvatar class="size-5 shrink-0" shape={timeline.bot!.avatar_shape} color={timeline.bot!.avatar_color} />
        <Sheet.Title class="min-w-0 flex-1 truncate text-lg font-semibold">{$t('botTopics.namedTopics', { name: timeline.bot!.name })}</Sheet.Title>
        <BotNewTopicButton mobile botId={chat.botId} onopen={selectTopic}/>
      {/snippet}
      <BotTopicList {chat} initialFilter={filter} onselect={selectTopic}/>
    </MobileBotSheet>
    <div
      data-mobile-toast-anchor
      bind:clientHeight={dockHeight}
      use:chromeMetrics={'--mobile-footer-h'}
      class="bot-chat-dock pointer-events-none absolute inset-x-0 bottom-0 z-10 [&>div]:pointer-events-auto"
    >
      {#if chat.detail.topic?.status==='archived'}<BotArchivedTopicBar {chat} topic={chat.detail.topic}/>{:else if !chat.view.topic || chat.detail.topic}
      {#if chat.queued}
        <p class="flex min-w-0 items-center gap-2 px-3 py-1 text-13 leading-5 text-muted-foreground" role="status">
          <ClockIcon class="size-4 shrink-0" aria-hidden="true" />
          <span class="truncate">{$t('bots.queuedAfterTurn')}</span>
        </p>
      {:else}
        <BotComposerStatus bot={timeline.bot} status={chat.workStatus} mobile />
      {/if}
      <ProfileHint {chat} name={timeline.bot.name} />
      {#if chat.actionError}
        <div role="alert" class="mx-4 mb-1 flex items-center gap-2 rounded-item border border-destructive/30 bg-destructive/10 px-3 py-2 text-13 text-destructive">
          <WarningCircleIcon class="size-4 shrink-0" weight="fill" />
          <span class="min-w-0 flex-1 break-words">{chat.actionError.message}</span>
          <button class="min-h-11 shrink-0 px-2 font-medium" onclick={chat.actionError.retry}>{$t('common.retry')}</button>
          <button class="grid size-11 shrink-0 place-items-center" aria-label={$t('common.close')} onclick={chat.dismissActionError}><XIcon class="size-4" /></button>
        </div>
      {/if}
      {#key chat.draftId}<MobileMessageComposer
        bind:this={chat.composer}
        bind:value={chat.draft}
        draftId={chat.draftId} topicTitle={chat.detail.topic?.title} topics={chat.composerTopics}
        topicsLoading={chat.topicsLoading} onCreateTopic={chat.createTopic}
        placeholder={chat.composerPlaceholders($t)}
        onSelectTopic={openTopic}
        onWorkflowOpen={openWorkflow}
        busy={chat.reloading}
        commands={online ? [{ name: '/reload', description: $t('bots.reload'), run: chat.reload }] : []}
        prefix={chat.quote ? chip : undefined}
        onRemovePrefix={() => chat.setQuote(null)}
        submitDisabled={!online || (!!chat.quote && !chat.draft.trim())}
        onSubmit={chat.send}
      />{/key}{/if}
    </div>
    {#if chat.detail.topic}
      <MobileBotSheet bind:open={topicMenu} title={'# ' + chat.detail.topic.title}>
        <BotTopicActions {chat} topic={chat.detail.topic} mobile />
        <div class="my-2 h-px bg-border"></div>
        <button class="mobile-row w-full" onclick={() => stack.back(() => (menu = true))}>
          <BotAvatar class="size-5" shape={timeline.bot.avatar_shape} color={timeline.bot.avatar_color} />
          <span class="min-w-0 flex-1 truncate text-left">{timeline.bot.name}</span>
          <span class="text-xs text-muted-foreground">{$t('botTopics.tools')}</span><CaretRightIcon class="size-4" />
        </button>
      </MobileBotSheet>
    {/if}
    <MobileBotMenuSheet bind:open={menu} bot={timeline.bot} onselect={select} onsaved={() => timeline.refresh(true)} />
    <MobileBotSheet bind:open={bookmarks} title={$t('bots.bookmarks')}>
      <BotBookmarks bot={timeline.bot} topicId={chat.view.topic} mobile onchange={chat.changeBookmark}
        onjump={item => jumpFromList(item, true)} />
    </MobileBotSheet>
    <MobileBotTodoSheet bind:open={todos} {chat} oncontext={viewContext} onjump={jumpFromList} />
    <MobileBotContextSheet bind:open={context} bot={timeline.bot} id={contextId} fileLinkSession={timeline.fileLinkSession} onjump={jump} />
  {:else if timeline.refreshError}
    <div role="alert">
      {timeline.refreshError}
      <button class="min-h-11" onclick={() => timeline.refresh(true)}>{$t('common.retry')}</button>
    </div>
  {:else}<MobileBotChatSkeleton />{/if}
</section>
