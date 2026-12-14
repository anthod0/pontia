<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import BoundSchedules from '../../../features/schedules/BoundSchedules.svelte'
  import { useMobileHeader } from '../../../shell/mobile/header'
  import { onMount } from 'svelte'
  import { t } from '$lib/i18n'
  import { sessionChatTitle } from '$lib/session-chat/sessionChat'
  import { isExecutingSessionState } from '$lib/sessionState'
  import { chromeMetrics } from '$lib/mobile/chromeMetrics'
  import { provideFilePreviewNavigator } from '../../../components/chat/filePreviewContext'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import type { SessionChatController } from '../../../features/sessions/sessionChat.svelte'
  import SessionFeed from '../../shared/sessions/SessionFeed.svelte'
  import MobileMessageComposer from '../chat/MobileMessageComposer.svelte'
  import QueuedMessages from '../../../components/chat/QueuedMessages.svelte'
  import RenameSessionDialog from '../../../components/chat/RenameSessionDialog.svelte'
  import MobileSessionActionSheet from './MobileSessionActionSheet.svelte'
  import MobileSessionStepsCard from './MobileSessionStepsCard.svelte'
  import MobileSessionMetaStrip from './MobileSessionMetaStrip.svelte'
  import SessionInteractions from '../../../components/chat/SessionInteractions.svelte'
  let { chat }: { chat: SessionChatController } = $props()
  const { title: heading, action, chatMenu } = useMobileHeader()
  const session = $derived(chat.selectedSession),
    draft = $derived(chat.chatDraft)
  let menu = $state<MobileSessionActionSheet>(),
    menuOpen = $state(false),
    rename = $state(false),
    height = $state(100)
  provideFilePreviewNavigator({ open: (file) => menu?.openFile(file) })
  function openMenu() {
    if (session) menuOpen = true
  }
  onMount(() => {
    chatMenu.set(openMenu)
    heading.set(title)
    action.set(more)
    return () => {
      chatMenu.set(null)
      heading.set(null)
      action.set(null)
    }
  })
</script>

{#snippet title()}
  {#if session}
    <button
      class="mobile-glass flex min-h-11 min-w-0 items-center rounded-chip px-4 text-left"
      onclick={openMenu}
    >
      <strong class="truncate">{sessionChatTitle(session, $t)}</strong>
    </button>
  {/if}
{/snippet}
{#snippet more()}{#if session}<button
      class="mobile-icon mobile-glass"
      aria-label={$t('chat.actions')}
      onclick={openMenu}><DotsThreeVerticalIcon weight="bold" /></button
    >{/if}{/snippet}
<SessionFeed {chat} composerHeight={height} onWorkflowOpen={(workflowId) => menu?.openWorkflow(workflowId)}>
  {#snippet stepsCard(steps, active)}{#if session}<MobileSessionStepsCard
        {steps}
        {active}
        {session}
      />{/if}{/snippet}
</SessionFeed>
{#if session}
  <div
    data-mobile-toast-anchor
    class="bot-chat-dock absolute inset-x-0 bottom-0 z-10 px-3 pb-[max(.5rem,env(safe-area-inset-bottom))]"
    bind:clientHeight={height}
    use:chromeMetrics={'--mobile-footer-h'}
  >
    <QueuedMessages
      sessionId={session.session_id}
      messages={chat.queuedMessages}
      displayedInboxId={chat.displayedInboxId}
      busyMessageId={chat.queueActionMessageId}
      onCancel={chat.cancelQueueMessage}
    />
    {#if chat.selectedCompaction?.phase === 'failed'}<ErrorToast message={chat.selectedCompaction.message} />{/if}
    <div class="flex items-center">
      <BoundSchedules mobile sessionId={session.session_id} />
      <MobileSessionMetaStrip
        {session}
        gitStatus={chat.selectedSessionGitStatus}
        items={chat.selectedSessionMetadataItems}
        summary={chat.selectedSessionMetadataSummary}
        refresh={chat.refreshCurrentSessionGitStatus}
      />
    </div>
    <MobileMessageComposer
      bind:value={$draft}
      draftId={'session:' + session.session_id}
      onWorkflowOpen={(workflowId) => menu?.openWorkflow(workflowId)}
      workspaceId={session.workspace_id ?? undefined}
      commands={chat.commands}
      autofocus={chat.autofocusComposer}
      busy={chat.submitting || chat.actionBusy}
      submitDisabled={!chat.canSend}
      onSubmit={(text) => chat.sendMessage(text, 'immediate')}
      onInterrupt={isExecutingSessionState(session.state) && session.capabilities.interrupt
        ? chat.interruptSelectedSession
        : undefined}
    >
      {#snippet tray()}<SessionInteractions sessionId={session.session_id} mobile />{/snippet}
    </MobileMessageComposer>
  </div>{/if}
{#if session}<MobileSessionActionSheet
    bind:this={menu}
    {session}
    bind:open={menuOpen}
    pin={() => chat.toggleSelectedSessionManagement('/pin')}
    archive={() => chat.toggleSelectedSessionManagement('/archive')}
    exit={chat.exitSelectedSession}
    compact={chat.compactSelectedSession}
    compacting={chat.selectedCompaction?.busy}
    rename={() => (rename = true)}
  />
  <RenameSessionDialog
    {session}
    bind:open={rename}
    busy={chat.actionBusy}
    error={chat.actionError}
    onConfirm={async (title) => {
      await chat.renameSelectedSession(title)
      if (!chat.actionError) rename = false
    }}
  />{/if}
