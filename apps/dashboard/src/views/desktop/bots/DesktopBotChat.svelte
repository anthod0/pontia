<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import BotTopicCapsule from '../../../components/bots/BotTopicCapsule.svelte'
  import { useTopBarTopic } from '../../../components/layout/topBarAction'
  import { t } from '$lib/i18n'
  import BotComposerStatus from '../../../components/bots/BotComposerStatus.svelte'
  import { Button } from '$lib/components/ui/button/index.js'
  import MessageComposer from '../../../components/chat/MessageComposer.svelte'
  import BotChatSkeleton from '../../../components/bots/BotChatSkeleton.svelte'
  import { provideLocalhostPreview } from '../../../components/chat/localhostPreviewContext'
  import { provideFilePreviewNavigator } from '../../../components/chat/filePreviewContext'
  import ProfileHint from '../../../components/bots/ProfileHint.svelte'
  import BotQuoteChip from '../../../components/bots/BotQuoteChip.svelte'
  import DesktopBotPanel from './DesktopBotPanel.svelte'
  import type { BotChatController } from '../../../features/bots/botChat.svelte'
  import BotArchivedBar from '../../../components/bots/BotArchivedBar.svelte'
  import BotArchivedTopicBar from '../../../components/bots/BotArchivedTopicBar.svelte'
  import BotConversation from '../../../components/bots/BotConversation.svelte'
  import { registerShortcut } from '$lib/shortcuts/dispatch'
  import { adjacentValue } from '$lib/shortcuts/sessionNavigation'
  import { openBotView } from '../../../features/bots/topicRoute'
  import { navigate } from '$lib/navigation'
  let {chat}: {chat:BotChatController} = $props()
  const timeline = $derived(chat.timeline)
  const topBarTopic = useTopBarTopic()
  $effect(() => {
    topBarTopic?.set(chat.view.topic ? topicCapsule : null)
    return () => topBarTopic?.set(null)
  })
  let panel = $state<DesktopBotPanel>()
  provideLocalhostPreview(target => panel?.openPreview(target))
  provideFilePreviewNavigator({open: file => panel?.openFile({ ...file, topicId: file.messageId ? chat.view.topic ?? undefined : undefined })})
  registerShortcut('switchBot', event => {
    const next = adjacentValue((chat.bots ?? []).map(bot => bot.bot_id), chat.botId, event.shiftKey ? -1 : 1)
    if (next && next !== chat.botId) void navigate(`/bots/${encodeURIComponent(next)}`, undefined, { preserveSidePanel: true })
  })
</script>
{#snippet topicCapsule(botName: string)}
  <BotTopicCapsule {chat} {botName} />
{/snippet}
{#snippet chip()}
  {#if chat.quote}<BotQuoteChip quote={chat.quote} speaker={chat.quoteSpeaker(chat.quote)} image={chat.quoteImage(chat.quote)} onremove={() => chat.setQuote(null)} />{/if}
{/snippet}
{#snippet refreshFailure()}
  <ErrorToast message={timeline.refreshError} /><Button size="xs" variant="ghost" onclick={() => timeline.refresh(true)}>{$t('common.retry')}</Button>
{/snippet}

{#if timeline.bot}
  <DesktopBotPanel recentFileActions={chat.recentFileActions} topicTitle={chat.detail.topic?.title} ondraft={chat.automationDraft} bind:this={panel} bot={timeline.bot} count={chat.openTodoCount} fileLinkSession={timeline.fileLinkSession} onjump={chat.jumpTo} onquote={chat.addQuote} onworkflowquote={chat.addWorkflowReference} onreply={chat.replyTodo} bookmarkOrderTime={chat.bookmarkOrderTime} onbookmarkchange={chat.changeBookmark} ontodochange={chat.changeTodo} />
  <!-- The feed scrolls beneath the transparent top bar, like the Session chat page. -->
  <section class="[:root:has(.connection-notice)_&]:pt-14 mx-auto -mt-12 flex h-dvh max-w-3xl flex-col" aria-label={timeline.bot.name}>
    <BotConversation {chat} oncontext={id=>panel?.viewContext(id)} onworkflowopen={id=>panel?.viewWorkflow(id)} ontodos={()=>panel?.viewTodos()} />
    <div class:px-1={!chat.view.topic} class:px-6={!!chat.view.topic} class="bot-chat-dock min-w-0 relative shrink-0 pt-2 pb-[max(1rem,env(safe-area-inset-bottom))]">
      {#if timeline.refreshError}
        <div class="flex items-center justify-center gap-2 text-xs text-muted-foreground" role="alert">
          {timeline.refreshError}
          <Button size="xs" variant="ghost" onclick={() => timeline.refresh(true)}>{$t('common.retry')}</Button>
        </div>
      {/if}
      {#if timeline.bot.archived_at}
        <BotArchivedBar id={chat.botId} date={timeline.bot.archived_at}/>
      {:else if chat.detail.topic?.status === 'archived'}<BotArchivedTopicBar {chat} topic={chat.detail.topic}/>{:else if !chat.view.topic || chat.detail.topic}
      {#if !chat.typing || chat.workStatus.kind === 'working'}
        <BotComposerStatus bot={timeline.bot} status={chat.workStatus} />
      {/if}
      <ProfileHint {chat} name={timeline.bot.name} />
      {#if chat.automationHint}<p class="px-3 py-1 text-xs text-muted-foreground">{chat.automationHint}</p>{/if}
      {#key chat.draftId}<MessageComposer bind:this={chat.composer} draftId={chat.draftId} bind:value={chat.draft} topicTitle={chat.detail.topic?.title} topics={chat.composerTopics} mentions={chat.mentions}
        topicsLoading={chat.topicsLoading} onCreateTopic={chat.createTopic}
        onSelectTopic={id => void openBotView(chat.botId, { topic: id })} placeholder={chat.composerPlaceholders($t)} fullscreen
        onWorkflowOpen={(workflowId) => panel?.viewWorkflow(workflowId)}
        prefix={chat.quote ? chip : undefined}
        onRemovePrefix={() => chat.setQuote(null)}
        submitDisabled={chat.quote !== null && !chat.draft.trim()}
        busy={chat.reloading} commands={[{ name: '/reload', description: $t('bots.reload'), run: chat.reload }]}
        onSubmit={chat.send} />{/key}{/if}
    </div>
  </section>
{:else if timeline.refreshError}
  {@render refreshFailure()}
{:else}
  <BotChatSkeleton />
{/if}
