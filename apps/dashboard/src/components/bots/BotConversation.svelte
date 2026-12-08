<script lang="ts">
  import {tick} from 'svelte'
  import type {BotMessage, BotWorkflowEntry} from '../../api/types'
  import {openBotView} from '../../features/bots/topicRoute'
  import BotTopicDetail from './BotTopicDetail.svelte'
  import BotMessageRow from './BotMessageRow.svelte'
  import BotCreateTopicDialog from './BotCreateTopicDialog.svelte'
  import { compareBotEntries } from '$lib/botTimeline.svelte'
  import BotNoReplyNotice from './BotNoReplyNotice.svelte'
  import BotPeerExchange from './BotPeerExchange.svelte'
  import BotMessageFeed from './BotMessageFeed.svelte'
  import { t } from '$lib/i18n'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import BotMessageActions from './BotMessageActions.svelte'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import WorkflowReferenceCard from '../../features/workflows/WorkflowReferenceCard.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { useDeviceRuntime } from '../../device/context'
  import { botWorkflowsQuery } from '../../features/workflows/queries'
  let { chat, oncontext, onworkflowopen, ontodos, bottomInset = 0, mobile = false }: {chat: BotChatController; bottomInset?: number; mobile?: boolean; oncontext:(id:string)=>void; onworkflowopen:(id:string)=>void; ontodos:()=>void} = $props()
  const timeline = $derived(chat.timeline)
  let creating=$state<BotMessage|null>(null)
  function topicAction(message:BotMessage){
    const topic=message.root_topic ?? message.topics?.[0]
    if(topic) void openBotView(chat.botId,{topic:topic.id,message:message.id})
    else creating=message
  }
  let feedRoot = $state<HTMLElement>()
  let actions = $state<BotMessageActions>()
  let rawId = $state<string | null>(null)
  const device = useDeviceRuntime()
  const bots = createQuery(() => ({ queryKey: ['bots'], queryFn: ({ signal }) => device.api.listBots(signal) }), () => device.queryClient)
  const workflows = createQuery(() => botWorkflowsQuery(device, chat.botId, chat.view.topic), () => device.queryClient)

</script>
{#snippet workflowRow(entry: BotWorkflowEntry)}
  <div class="flex justify-start">
    <div class="w-full max-w-sm space-y-1">
      <WorkflowReferenceCard workflowId={entry.workflow_id} title={entry.title} workflow={workflows.data?.find(item => item.workflow_id === entry.workflow_id)} onopen={onworkflowopen} />
      <div class="flex justify-start px-1 text-xs text-muted-foreground"><MessageTime value={entry.created_at} /></div>
    </div>
  </div>
{/snippet}
{#snippet messageRow(entry: BotMessage)}
  <BotMessageRow workflows={workflows.data} {entry} {chat} {mobile} {rawId} onhideraw={()=>rawId=null} {ontodos} {onworkflowopen} onmenu={(id,event)=>actions?.openMenu(id,event)}/>
{/snippet}
{#if creating}
  <BotCreateTopicDialog botId={chat.botId} message={creating} onclose={()=>creating=null} onopen={async id=>{
    creating=null
    await openBotView(chat.botId,{topic:id})
    await tick()
    chat.composer?.focusInput()
  }}/>
{/if}
    <BotMessageActions onraw={id => rawId = id} root={feedRoot} fileSessionId={timeline.fileLinkSession?.session_id} ontopic={chat.view.mode==='stream'?topicAction:undefined}
      entry={id => chat.view.topic ? (chat.detail.root?.id===id ? chat.detail.root : chat.detail.entries.find(row=>row.id===id)) : timeline.entries.find(row => row.id === id)} bind:this={actions} onbookmark={chat.changeBookmark} ontodo={chat.changeTodo} oncontext={id => oncontext(id)} onquote={chat.detail.topic?.status==='archived' ? undefined : chat.addQuote} />
    {#if chat.view.topic}
      {#key chat.view.topic}<BotTopicDetail bind:this={chat.feed} {chat} {mobile} {bottomInset} bind:root={feedRoot} row={messageRow} {workflowRow}/>{/key}
    {:else}
    <BotMessageFeed bind:this={chat.feed} bind:root={feedRoot} {timeline} botId={chat.botId} {bottomInset} typing={chat.typing} highlighted={chat.highlighted && !chat.highlightedPath && timeline.entries.some(row => row.id === chat.highlighted) ? chat.highlighted : null}>
      {#snippet row(entry)}
        {#if entry.kind === 'peer_exchange'}
          <BotPeerExchange exchange={entry} bot={timeline.bot} peer={bots.data?.find(bot => bot.bot_id === entry.peerId)} {mobile} />
        {:else if 'content' in entry}
          {@render messageRow(entry)}
        {:else if entry.kind === 'workflow'}
          {@render workflowRow(entry)}
        {:else if entry.kind === 'bot.no_reply'}
          <BotNoReplyNotice createdAt={entry.created_at} active={entry.id === chat.activeNoReplyId}
            historical={!!chat.latestReply && compareBotEntries(entry, chat.latestReply) < 0} idle={timeline.status.kind === 'idle'} retrying={chat.reloading}
            retried={entry.id === chat.activeNoReplyId && chat.noReplyRetried} retryable={chat.canRetryNoReply} {mobile} retry={chat.retryNoReply} />
        {:else}
          <p class="flex items-center justify-center gap-2 text-center text-xs text-muted-foreground">
            <WarningCircleIcon class="size-4 shrink-0" />
            {entry.kind === 'session.exited' ? $t('bots.sessionExited') : $t('bots.executionFailed')}
            <MessageTime value={entry.created_at} class="px-0" />
          </p>
        {/if}
      {/snippet}
    </BotMessageFeed>
{/if}
