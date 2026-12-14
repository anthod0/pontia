<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { workflowListQuery } from '../../../features/workflows/queries'
  import FailureNotice, { type FailureDiagnostic } from '$lib/components/FailureNotice.svelte'
  import AgentClientLoginDialog from '../../../components/settings/AgentClientLoginDialog.svelte'
  import { clientSessionLabel, sessionClientKey } from '../../../clients'
  import { useDeviceRuntime } from '../../../device/context'
  import { navigate } from '$lib/navigation'
  import type { AgentClientView, AgentClientAuthStatus, TurnView } from '../../../api/types'
  import ScheduleSource from '../../../features/schedules/ScheduleSource.svelte'
  import { t } from '$lib/i18n'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import SessionConversationSkeleton from '$lib/components/session-chat/SessionConversationSkeleton.svelte'
  import * as Alert from '$lib/components/ui/alert/index.js'
  import SessionConversation from '$lib/components/session-chat/SessionConversation.svelte'
  import AgentStatus from '$lib/components/session-chat/AgentStatus.svelte'
  import ScrollToBottomButton from '../../../components/chat/ScrollToBottomButton.svelte'
  import type { SessionChatController } from '../../../features/sessions/sessionChat.svelte'
  import type { ComponentProps } from 'svelte'
  let bottomSentinel = $state<HTMLElement | null>(null)
  let scrollDownButton = $state<ScrollToBottomButton>()
  $effect(() => {
    const button = scrollDownButton
    chat.setHideScrollButton(() => button?.hide())
    return () => chat.setHideScrollButton()
  })
  let {
    chat,
    composerHeight,
    stepsCard,
    onWorkflowOpen,
  }: {
    chat: SessionChatController
    composerHeight: number
    stepsCard?: ComponentProps<typeof SessionConversation>['stepsCard']
    onWorkflowOpen?: ComponentProps<typeof SessionConversation>['onWorkflowOpen']
  } = $props()
  const pendingHistoryForks = $derived(chat.pendingHistoryForks)
  const selectedSession = $derived(chat.selectedSession)
  const device = useDeviceRuntime()
  let login = $state<{ client: AgentClientView; auth: AgentClientAuthStatus } | null>(null)
  let loginOpen = $state(false)
  async function openLogin() {
    const session = selectedSession
    if (!session) return
    const key = sessionClientKey(session) ?? 'default'
    const client = (await device.api.listAgentClients()).find(c => c.client_type === session.client_type && c.client_key === key)
    if (selectedSession?.session_id !== session.session_id) return
    if (!client?.auth_supported) {
      await navigate('/settings/clients', {client: session.client_type + ':' + key})
      return
    }
    const auth = await device.api.getAgentClientAuth(client)
    if (selectedSession?.session_id !== session.session_id) return
    if (!auth.methods.length) {
      await navigate('/settings/clients', {client: session.client_type + ':' + key})
      return
    }
    login = {client, auth}
    loginOpen = true
  }
  const workflows = createQuery(() => ({
    ...workflowListQuery(device, {kind: 'session', id: chat.selectedSessionId}),
    enabled: chat.messages.some(message => message.content.includes('<workflow ')),
  }), () => device.queryClient)
  const timelineState = $derived(chat.timelineState)
  const visibleTurns = $derived(chat.selectedTurns.filter(turn =>
    !turn.failure ||
    !chat.sessionSupportsTimeline(selectedSession) ||
    $timelineState.groups.some(group => group.turn_id === turn.turn_id) ||
    turn.turn_id === $timelineState.latestTurnId ||
    turn.turn_id === selectedSession?.current_turn_id ||
    chat.selectedTurns.length === 1 ||
    chat.messages.some(message => message.turnId === turn.turn_id)
  ))
  const hasFailure = $derived(!!selectedSession?.failure || visibleTurns.some(turn => turn.failure))
  const owner = $derived(selectedSession?.ownership)
  const sessionDetailError = $derived(chat.sessionDetailError)
  const sessionDetailErrorKind = $derived(chat.sessionDetailErrorKind)
  const sessionDetailLoading = $derived(chat.sessionDetailLoading)
  const previewHistory = $derived(
    !selectedSession && $sessionDetailLoading && chat.conversationTimelineItems.length > 0 && chat.messages.length > 0
  )
  const missingSession = $derived(!selectedSession && !previewHistory)
  let revealedSessionId = $state<string | null>(null)
  $effect(() => {
    if (chat.hasProvisionalInput) revealedSessionId = chat.selectedSessionId
    else if (revealedSessionId !== chat.selectedSessionId) revealedSessionId = null
  })
  const concealForScroll = $derived(
    !hasFailure && (chat.initialChatScrollPending || chat.transcriptResolving) &&
    !chat.hasProvisionalInput && revealedSessionId !== chat.selectedSessionId
  )
  function diagnostic(turn: TurnView | null): FailureDiagnostic {
    const session = selectedSession!
    const event = chat.failureEvents.findLast(e => turn
      ? e.turn_id === turn.turn_id && ['turn.failed','turn.dispatch_failed','turn.interrupted'].includes(e.type)
      : ['session.error','session.exited'].includes(e.type))
    return {
      ...(turn ? turn.failure! : session.failure!),
      session_id: session.session_id,
      turn_id: turn?.turn_id,
      event_type: event?.type,
      time: event?.time ?? turn?.completed_at ?? session.updated_at,
    }
  }
</script>

{#snippet failureRow(group: (TurnView | null)[])}
  {@const turn = group[group.length - 1]}
  {@const latest = diagnostic(turn)}
  {#if selectedSession}
    <FailureNotice failure={latest} earlier={group.slice(0, -1).map(diagnostic)} sessionId={latest.session_id}
      turnId={turn?.turn_id} client={clientSessionLabel(selectedSession)} clientType={selectedSession.client_type}
      clientKey={sessionClientKey(selectedSession)} eventType={latest.event_type} time={latest.time}
      startup={!turn && chat.selectedTurns.length <= 1} expanded={group.length === 1 && !turn && chat.selectedTurns.length <= 1}
      onretry={() => chat.retryFailure(turn?.turn_id)} onlogin={openLogin} onmodel={() => chat.openNewChat()} />
  {/if}
{/snippet}
{#if login}<AgentClientLoginDialog bind:open={loginOpen} client={login.client} auth={login.auth} onSignedIn={() => loginOpen = false}/>{/if}

<section
  class="flex flex-col gap-4 pb-[var(--chat-bottom-padding)]"
  style={`--chat-top-offset: 4rem; --chat-bottom-padding: calc(${composerHeight + 16}px + ${chat.pinnedToBottom ? 'var(--mobile-toast-inset, 0px)' : '0px'}); --chat-composer-height: ${composerHeight}px`}
>
  {#if owner?.application_id === 'schedule' && owner.schedule_id && owner.scheduled_for && owner.device_timezone}
    <ScheduleSource id={owner.schedule_id} scheduledFor={owner.scheduled_for} zone={owner.device_timezone}/>
  {/if}
  {#if selectedSession?.control_connected === false}
    <Alert.Root variant="destructive"><Alert.Description>{$t(
        selectedSession.control_disconnected_reason === 'unsupported_protocol_version'
          ? 'chat.controlProtocolMismatch'
          : 'chat.clientDisconnected'
      )}</Alert.Description></Alert.Root>
  {/if}
  {#if chat.controlDetails?.diagnostic}
    <Alert.Root
      variant={chat.controlDetails.diagnostic.kind === 'error' ? 'destructive' : 'default'}
      role={chat.controlDetails.diagnostic.kind === 'error' ? 'alert' : 'status'}
      class="mx-auto w-full max-w-[760px]"
    >
      <WarningCircleIcon class="size-4" />
      <Alert.Title>
        {$t(chat.controlDetails.diagnostic.kind === 'error' ? 'chat.clientConnectionFailed' : 'chat.clientReconnecting')}
      </Alert.Title>
      {#if chat.controlDetails.diagnostic.message}
        <Alert.Description>{chat.controlDetails.diagnostic.message}</Alert.Description>
      {/if}
    </Alert.Root>
  {/if}
  {#if selectedSession && chat.controlDetails && (selectedSession.capabilities.accept_task || chat.controlDetails.unavailableReason) && (chat.controlDetails.unavailableReason || chat.controlDetails.profile?.error || !chat.sessionSupportsTimeline(selectedSession))}
    <div class="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
      {#if chat.controlDetails.unavailableReason}
        <Alert.Root class="border-warning/30"><Alert.Description>{chat.controlDetails.unavailableReason}</Alert.Description></Alert.Root>
      {/if}
      {#if chat.controlDetails.profile?.error}
        <Alert.Root variant="destructive"><Alert.Description>{chat.controlDetails.profile.error}</Alert.Description></Alert.Root>
      {/if}
      {#if !chat.sessionSupportsTimeline(selectedSession)}<span>{$t('chat.historyUnavailable')}</span>{/if}
    </div>
  {/if}
  {#if $sessionDetailError && selectedSession}
    <Alert.Root variant="destructive" role="alert" class="mx-auto w-full max-w-[760px]">
      <WarningCircleIcon class="size-4" />
      <Alert.Title>{$t('chat.refreshFailed')}</Alert.Title>
      <Alert.Description>{$sessionDetailError} {$t('chat.lastSnapshot')}</Alert.Description>
    </Alert.Root>
  {/if}
  {#if chat.deliveryError}<Alert.Root variant="destructive"><Alert.Description>{chat.deliveryError}</Alert.Description></Alert.Root>{/if}
  {#if chat.actionError}
    <ErrorToast message={chat.actionError} />
  {/if}
  <div class="mx-auto min-w-0 w-full max-w-[760px] flex-1">
    <div class="relative flex min-w-0 flex-col rounded-none bg-transparent">
      {#if $sessionDetailLoading && missingSession}
        <SessionConversationSkeleton class="min-h-80" />
      {:else if missingSession && $sessionDetailErrorKind !== 'not_found'}
        <Empty.Root class="h-full">
          <Empty.Header>
            <Empty.Title
              >{$sessionDetailErrorKind === 'authentication'
                ? $t('auth.required')
                : $sessionDetailErrorKind === 'network'
                  ? $t('connection.failed')
                  : $t('chat.loadFailed')}</Empty.Title
            >
            <Empty.Description
              >{$sessionDetailError ?? $t('chat.loading')} {$t('chat.reloadOnReconnect')}</Empty.Description
            >
          </Empty.Header>
          <Empty.Content
            ><Button
              onclick={() => void chat.loadSelectedSession(chat.selectedSessionId)}
              disabled={$sessionDetailLoading}>{$t('common.retry')}</Button
            ></Empty.Content
          >
        </Empty.Root>
      {:else if missingSession}
        <Empty.Root class="h-full">
          <Empty.Header>
            <Empty.Title>{$t('chat.notFound')}</Empty.Title>
            <Empty.Description>{$t('chat.chooseSession')}</Empty.Description>
          </Empty.Header>
          <Empty.Content><Button onclick={() => chat.openNewChat()}>{$t('chat.startNew')}</Button></Empty.Content>
        </Empty.Root>
      {:else}
        <div
          data-chat-initial-scroll-pending={concealForScroll ? 'true' : 'false'}
          class={concealForScroll ? 'relative min-h-80' : 'relative'}
        >
          {#if chat.initialChatScrollPending && concealForScroll}
            <SessionConversationSkeleton class="pointer-events-none absolute inset-x-0 top-0 z-10" />
          {/if}
          <div class={concealForScroll ? 'opacity-0' : ''}>
            {#if selectedSession && (!chat.sessionSupportsTimeline(selectedSession) || chat.timelineUnavailable) && !hasFailure}
              {#if selectedSession.state === 'waiting_for_interaction'}
                <AgentStatus state={selectedSession.state} />
              {/if}
              <Empty.Root data-timeline-status={$timelineState.status} class="min-h-80">
                <Empty.Header>
                  <Empty.Title>{$t('chat.conversationUnavailable')}</Empty.Title>
                  <Empty.Description
                    >{!chat.sessionSupportsTimeline(selectedSession)
                      ? (selectedSession.timeline_unavailable_reason ?? $t('chat.noConversationHistory'))
                      : $timelineState.error}</Empty.Description
                  >
                </Empty.Header>
                <Empty.Content>
                  <Button variant="outline" onclick={() => chat.loadSelectedSession(chat.selectedSessionId)}
                    >{$t('chat.retryHistory')}</Button
                  >
                </Empty.Content>
              </Empty.Root>
            {:else}
              {#if chat.compactedHistoryNotice}
                <p role="status" class="py-2 text-sm text-muted-foreground">{$t('compaction.earlierHistory')}</p>
              {/if}
              {#if $timelineState.status === 'pending' && $timelineState.items.length > 0}
                <p role="status" class="py-2 text-sm text-muted-foreground">{$t('chat.loadingHistory')}</p>
              {/if}
              {#if $timelineState.compactionHistoryError}
                <Alert.Root class="my-3" role="status">
                  <WarningCircleIcon class="size-4" />
                  <Alert.Title>{$t('chat.compactionHistoryUnavailable')}</Alert.Title>
                  <Alert.Description>
                    {$timelineState.compactionHistoryError}
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={$timelineState.refreshing}
                      onclick={() => void chat.refreshSessionTimeline(chat.selectedSessionId)}
                      >{$t('common.retry')}</Button
                    >
                  </Alert.Description>
                </Alert.Root>
              {/if}
              {#each $timelineState.groups.filter((group) => group.history_issue) as group (group.turn_id)}
                <Alert.Root class="my-3" role="status">
                  <WarningCircleIcon class="size-4" />
                  <Alert.Title>{$t('chat.historyUnassociated')}</Alert.Title>
                  <Alert.Description>
                    {#if group.history_issue === 'topology_unknown'}
                      {$t('chat.branchUnconfirmed')}
                    {:else}
                      {$t('chat.unconfirmedRange')}
                    {/if}
                  </Alert.Description>
                </Alert.Root>
              {/each}
            {/if}
            {#if previewHistory || chat.showConversation || hasFailure}
              {#key chat.selectedSessionId}
                <SessionConversation
                  {stepsCard}
                  {failureRow}
                  hasSessionFailure={!!selectedSession?.failure}
                  messages={chat.messages}
                  timelineItems={chat.conversationTimelineItems}
                  compactionBusy={chat.selectedCompaction?.busy ?? false}
                  sessionId={chat.selectedSessionId}
                  workspace={selectedSession?.workspace}
                  turns={visibleTurns}
                  workflows={workflows.data}
                  sessionState={selectedSession?.state}
                  activeTurnId={selectedSession?.current_turn_id}
                  historyLoaded={chat.historyLoaded}
                  hasQueuedMessages={chat.queuedMessages.length > 0}
                  loading={(chat.initialChatScrollPending ||
                    chat.transcriptResolving ||
                    $sessionDetailLoading ||
                    $timelineState.loading ||
                    $timelineState.status === 'pending') &&
                    !chat.messages.length && !hasFailure}
                  hasMoreHistory={$timelineState.hasMore}
                  historyLoading={$timelineState.refreshKind === 'history'}
                  historyObserverEnabled={chat.historyObserverEnabled}
                  branchActionInputs={chat.branchActionInputs}
                  branchActionBusy={chat.branchActionSubmitting}
                  onBranchEdit={chat.editHistoricalMessage}
                  onLoadMoreHistory={chat.loadEarlierMessages}
                  {onWorkflowOpen}
                />
              {/key}
            {/if}
          </div>
        </div>
        {#each $pendingHistoryForks.filter((operation) => operation.sourceSessionId === chat.selectedSessionId || operation.sessionId === chat.selectedSessionId) as operation (operation.operationId)}
          <Alert.Root variant="destructive" class="mx-4 my-2">
            <WarningCircleIcon class="size-4" />
            <Alert.Title
              >{operation.stage === 'fork_failed'
                ? $t('chat.forkFailed')
                : operation.stage === 'session_pending'
                  ? $t('chat.forkPending')
                  : operation.stage === 'input_unconfirmed'
                    ? $t('chat.submissionUnconfirmed')
                    : $t('chat.forkUnconfirmed')}</Alert.Title
            >
            <Alert.Description>
              {operation.error ?? $t('chat.recoverProgress')}
              <div class="mt-2 flex gap-2">
                {#if operation.stage === 'fork_failed'}
                  <Button
                    variant="outline"
                    size="sm"
                    onclick={() => chat.device.historyForks.forget(operation.operationId)}
                    >{$t('common.dismiss')}</Button
                  >
                {:else}
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={chat.branchActionSubmitting}
                    onclick={() => chat.recoverHistoryFork(operation)}>{$t('chat.recoverEdit')}</Button
                  >
                {/if}
              </div>
            </Alert.Description>
          </Alert.Root>
        {/each}

        {#if chat.branchActionError}
          <ErrorToast message={chat.branchActionError} />
        {/if}
        <div
          aria-hidden="true"
          class="absolute bottom-0 h-px w-px"
          data-chat-bottom-sentinel
          bind:this={bottomSentinel}
        ></div>
        <ScrollToBottomButton
          bind:this={scrollDownButton}
          sentinel={bottomSentinel}
          onpinnedchange={(pinned) => (chat.pinnedToBottom = pinned)}
          onclick={chat.scrollChatToBottom}
          class="chat-scroll-button fixed bottom-[calc(var(--chat-composer-height)+0.5rem)] left-0 right-0 lg:right-[var(--file-preview-width,0px)] z-40 px-4 transition-[left] duration-200 ease-linear md:left-[var(--sidebar-width)] md:px-8 group-has-data-[state=collapsed]/sidebar-wrapper:md:left-[var(--sidebar-width-icon)]"
        />
      {/if}
    </div>
  </div>
</section>
