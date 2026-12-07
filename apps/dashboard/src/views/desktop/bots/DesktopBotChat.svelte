<script lang="ts">
  import { toast } from 'svelte-sonner'
  import { t } from '$lib/i18n'
  import { botWorkStatusLabel } from '$lib/i18n/status'
  import { Button } from '$lib/components/ui/button/index.js'
  import MessageComposer from '../../../components/chat/MessageComposer.svelte'
  import BotAvatar from '../../../components/bots/BotAvatar.svelte'
  import BotChatSkeleton from '../../../components/bots/BotChatSkeleton.svelte'
  import { provideLocalhostPreview } from '../../../components/chat/localhostPreviewContext'
  import { provideFilePreviewNavigator } from '../../../components/chat/filePreviewContext'
  import ProfileHint from '../../../components/bots/ProfileHint.svelte'
  import BotQuoteChip from '../../../components/bots/BotQuoteChip.svelte'
  import DesktopBotPanel from './DesktopBotPanel.svelte'
  import type { BotChatController } from '../../../features/bots/botChat.svelte'
  import BotTopicStatus from '../../../components/bots/BotTopicStatus.svelte'
  import BotTopicList from '../../../components/bots/BotTopicList.svelte'
  import BotArchivedTopicBar from '../../../components/bots/BotArchivedTopicBar.svelte'
  import BotConversation from '../../../components/bots/BotConversation.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { useDeviceRuntime } from '../../../device/context'
  import { registerShortcut } from '$lib/shortcuts/dispatch'
  import { adjacentValue } from '$lib/shortcuts/sessionNavigation'
  import { navigate } from '$lib/navigation'
  let {chat}: {chat:BotChatController} = $props()
  const device = useDeviceRuntime()
  const bots = createQuery(() => ({
    queryKey: ['bots'],
    queryFn: ({ signal }) => device.api.listBots(signal),
  }), () => device.queryClient)
  const timeline = $derived(chat.timeline)
  let panel = $state<DesktopBotPanel>()
  provideLocalhostPreview(target => panel?.openPreview(target))
  provideFilePreviewNavigator({open: file => panel?.openFile(file)})
  registerShortcut('switchBot', event => {
    const next = adjacentValue((bots.data ?? []).map(bot => bot.bot_id), chat.botId, event.shiftKey ? -1 : 1)
    if (next && next !== chat.botId) void navigate(`/bots/${encodeURIComponent(next)}`, undefined, { preserveSidePanel: true })
  })
  const { sseStatus } = device.connection
  // The feed stays usable after a failed refresh, so the error stays up until a refresh succeeds.
  $effect(() => {
    const message = timeline.bot ? timeline.refreshError : ''
    if (!message || $sseStatus !== "open") return
    toast.error(message, {
      id: 'bot-refresh-error',
      duration: Number.POSITIVE_INFINITY,
      dismissible: false,
      important: true,
      action: { label: $t('common.retry'), onClick: event => { event.preventDefault(); timeline.refresh(true) } },
    })
    return () => toast.dismiss('bot-refresh-error')
  })

</script>
{#snippet chip()}
  {#if chat.detail.topic}<span class="rounded-chip bg-muted px-2 text-xs"># {chat.detail.topic.title}</span>{/if}
  {#if chat.quote}<BotQuoteChip quote={chat.quote} speaker={chat.quoteSpeaker(chat.quote)} image={chat.quoteImage(chat.quote)} onremove={() => chat.setQuote(null)} />{/if}
{/snippet}
{#snippet refreshFailure()}
  <div class="flex items-center justify-center gap-2 text-sm" role="alert">
    {timeline.refreshError}
    <Button size="xs" variant="ghost" onclick={() => timeline.refresh(true)}>{$t('common.retry')}</Button>
  </div>
{/snippet}

{#if timeline.bot}
  <DesktopBotPanel bind:this={panel} bot={timeline.bot} count={timeline.openTodoCount} fileLinkSession={timeline.fileLinkSession} onjump={chat.jumpTo} onquote={chat.addQuote} onworkflowquote={chat.addWorkflowReference} onreply={chat.replyTodo} ontodochange={chat.changeTodo} />
  <!-- The feed scrolls beneath the transparent top bar, like the Session chat page. -->
  <section class={['mx-auto -mt-12 h-dvh', chat.view.topic ? 'grid max-w-6xl grid-cols-[minmax(0,1fr)_clamp(11rem,18%,15rem)] grid-rows-[3rem_auto_minmax(0,1fr)_auto]' : 'flex max-w-3xl flex-col']} aria-label={timeline.bot.name}>
    {#if chat.view.mode !== "stream"}<div class="h-12 shrink-0"></div>{/if}
    {#if chat.view.mode === "list"}<BotTopicList {chat}/>{:else}
    <BotConversation {chat} oncontext={id=>panel?.viewContext(id)} onworkflowopen={id=>panel?.viewWorkflow(id)} ontodos={()=>panel?.viewTodos()} />
    <div class="bot-chat-dock col-start-1 row-start-4 min-w-0 relative shrink-0 px-1 pt-2 pb-[max(1rem,env(safe-area-inset-bottom))]">
      {#if chat.detail.topic?.status==='archived'}<BotArchivedTopicBar {chat} topic={chat.detail.topic}/>{:else if !chat.view.topic || chat.detail.topic}
      {#if chat.detail.topic && chat.workStatus.kind !== 'idle'}
        <p class="mb-2 px-2 text-sm text-muted-foreground" role="status"><BotTopicStatus topic={chat.detail.topic} /></p>
      {:else if chat.workStatus.kind === 'processing' || chat.workStatus.kind === 'busy'}
        {#if !chat.typing}
          <p class="mb-2 flex items-start gap-2 px-2 text-sm leading-5 text-muted-foreground" role="status">
            <BotAvatar shape={timeline.bot.avatar_shape} color={timeline.bot.avatar_color} working class="size-5 shrink-0" />
            <span class="shimmer min-w-0">{botWorkStatusLabel(chat.workStatus, $t)}</span>
          </p>
        {/if}
      {:else if chat.workStatus.kind === 'working'}
        <p class="mb-2 flex items-start gap-2 px-2 text-sm leading-5 text-muted-foreground" role="status">
          <BotAvatar shape={timeline.bot.avatar_shape} color={timeline.bot.avatar_color} working class="size-5 shrink-0" />
          <span class="shimmer line-clamp-2 min-w-0 [overflow-wrap:anywhere]" title={chat.workStatus.title}>{chat.workStatus.title}</span>
        </p>
      {/if}
      <ProfileHint {chat} name={timeline.bot.name} />
      {#key chat.draftId}<MessageComposer bind:this={chat.composer} draftId={chat.draftId} bind:value={chat.draft} placeholder={$t(chat.view.topic?'botTopics.reply':'bots.message')} fullscreen
        onWorkflowOpen={(workflowId) => panel?.viewWorkflow(workflowId)}
        prefix={chat.view.topic || chat.quote ? chip : undefined}
        onRemovePrefix={() => chat.setQuote(null)}
        submitDisabled={chat.quote !== null && !chat.draft.trim()}
        busy={chat.reloading} commands={chat.view.topic ? [] : [{ name: '/reload', description: $t('bots.reload'), run: chat.reload }]}
        onSubmit={chat.send} />{/key}{/if}
    </div>
    {/if}
  </section>
{:else if timeline.refreshError}
  {@render refreshFailure()}
{:else}
  <BotChatSkeleton />
{/if}
