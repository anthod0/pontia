<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import BoundSchedules from '../../features/schedules/BoundSchedules.svelte'
  import { t } from '$lib/i18n';
  import type { MessageMode, QueuedMessageView, SessionView, WorkspaceGitStatusView } from '../../api/types'
  import { canSendSessionMessage } from '$lib/session-chat/sessionChat'
  import MessageComposer from './MessageComposer.svelte'
  import SessionInteractions from './SessionInteractions.svelte'
  import QueuedMessages from './QueuedMessages.svelte'
  import SessionMetadata from './SessionMetadata.svelte'
  import { type SessionMetadataItem } from './sessionMetadata'
  import type { ChatCommand } from '$lib/chatCommands'
  import { isExecutingSessionState } from '$lib/sessionState'
  import { type compactionStatus } from '$lib/session-chat/compaction'

  interface Props {
    commands: ChatCommand[]
    session: SessionView
    gitStatus?: WorkspaceGitStatusView
    metadataItems: SessionMetadataItem[]
    metadataSummary: string
    displayedInboxId?: string | null
    queuedMessages: QueuedMessageView[]
    queueBusyMessageId: string | null
    input: string
    height?: number
    submitting?: boolean
    actionBusy?: boolean
    compaction?: ReturnType<typeof compactionStatus>
    canSend?: boolean
    autofocus?: boolean
    onCancelQueuedMessage: (message: QueuedMessageView) => void
    onSend: (message: string, mode: MessageMode) => Promise<boolean>
    onInterrupt: () => void
    onFocus: () => void
    onRefreshGitStatus: () => void
    onWorkflowOpen: (workflowId: string) => void
  }

  let {
    commands,
    session,
    gitStatus,
    metadataItems,
    metadataSummary,
    queuedMessages,
    displayedInboxId,
    queueBusyMessageId,
    input = $bindable(''),
    height = $bindable(0),
    submitting = false,
    actionBusy = false,
    compaction = null,
    canSend = false,
    autofocus = false,
    onCancelQueuedMessage,
    onSend,
    onInterrupt,
    onFocus,
    onRefreshGitStatus,
    onWorkflowOpen,
  }: Props = $props()

  let composerDisabled = $derived(submitting || actionBusy)
  let executing = $derived(isExecutingSessionState(session.state))
  let interruptMode = $derived(executing && session.capabilities?.interrupt === true && input.trim() === '')
  let submitIntent: 'send' | 'steer' | 'queue' = $derived(executing ? (session.capabilities?.steer === true ? 'steer' : 'queue') : 'send')
  let cannotAcceptMessages = $derived(canSendSessionMessage(session, 'x') === false)
</script>

<div bind:clientHeight={height} data-chat-composer-dock="fixed" class="fixed bottom-0 left-0 right-0 lg:right-[var(--file-preview-width,0px)] z-30 bg-surface px-4 pb-[max(0.5rem,env(safe-area-inset-bottom))] md:pb-[max(1.25rem,env(safe-area-inset-bottom))] md:left-[var(--sidebar-width)] md:px-8 transition-[left] duration-200 ease-linear group-has-data-[state=collapsed]/sidebar-wrapper:md:left-[var(--sidebar-width-icon)]">
  <div aria-hidden="true" class="pointer-events-none absolute inset-x-0 bottom-full h-6 bg-linear-to-t from-surface to-surface/0 backdrop-blur-sm mask-t-from-0%"></div>
  <div class="mx-auto w-full max-w-[760px]">
    {#if compaction?.phase === 'failed'}
      <ErrorToast message={compaction.message} />
    {/if}
    <QueuedMessages
      sessionId={session.session_id}
      messages={queuedMessages}
      {displayedInboxId}
      busyMessageId={queueBusyMessageId}
      onCancel={onCancelQueuedMessage}
    />
    <MessageComposer draftId={`session:${session.session_id}`} bind:value={input} {commands} workspaceId={session.workspace_id} busy={submitting} busyKind={session.state === 'exited' || session.state === 'starting' ? 'resuming' : 'sending'} disabled={composerDisabled} submitDisabled={!canSend} submitDisabledHint={cannotAcceptMessages ? $t('chat.cannotAcceptMessages') : undefined} {submitIntent} fullscreen {autofocus} {interruptMode} interruptBusy={actionBusy} onSubmit={onSend} {onInterrupt} {onFocus} {onWorkflowOpen}>
      {#snippet tray()}<SessionInteractions sessionId={session.session_id} />{/snippet}
      {#snippet header()}
        <div class="flex min-w-0 flex-1 items-center">
          <SessionMetadata {session} {gitStatus} {metadataItems} {metadataSummary} {onRefreshGitStatus} />
          <BoundSchedules sessionId={session.session_id} />
        </div>
      {/snippet}
    </MessageComposer>
    {#if cannotAcceptMessages}
      <p class="mt-2 text-xs text-muted-foreground">{$t('chat.cannotAcceptMessages')}</p>
    {/if}
  </div>
</div>
