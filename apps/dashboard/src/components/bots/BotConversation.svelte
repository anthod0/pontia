<script lang="ts">
  import BotTriggerEvent from './BotTriggerEvent.svelte'
  import {tick} from 'svelte'
  import type {BotMessage, BotNotice, BotWorkflowEntry} from '../../api/types'
  import {openBotView} from '../../features/bots/topicRoute'
  import BotTopicDetail from './BotTopicDetail.svelte'
  import BotMessageRow from './BotMessageRow.svelte'
  import BotCreateTopicDialog from './BotCreateTopicDialog.svelte'
  import BotNoReplyNotice from './BotNoReplyNotice.svelte'
  import BotPeerExchange from './BotPeerExchange.svelte'
  import BotMessageFeed from './BotMessageFeed.svelte'
  import BotFailureNotice from './BotFailureNotice.svelte'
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
  const workflows = createQuery(() => botWorkflowsQuery(device, chat.botId, chat.view.topic), () => device.queryClient)

</script>
{#snippet noticeRow(notices: BotNotice[])}
  <BotFailureNotice {chat} {notices} />
{/snippet}
{#snippet workflowRow(entry: BotWorkflowEntry)}
  <div class="flex justify-start">
    <div class="w-full max-w-sm space-y-1">
      <WorkflowReferenceCard workflowId={entry.workflow_id} title={entry.title} entry={entry} workflow={workflows.data?.find(item => item.workflow_id === entry.workflow_id)} onopen={onworkflowopen} />
      <div class="flex justify-start px-1 text-xs text-muted-foreground"><MessageTime value={entry.created_at} /></div>
    </div>
  </div>
{/snippet}
{#snippet messageRow(entry: BotMessage)}
  <BotMessageRow workflows={workflows.data} {entry} {chat} {mobile} {rawId} onhideraw={()=>rawId=null} {ontodos} {onworkflowopen} onmenu={(id,event,details)=>actions?.openMenu(id,event,details)}/>
  {#if !timeline.bot?.archived_at && chat.unansweredId === entry.id}
    <div class="mt-3"><BotNoReplyNotice retrying={chat.reloading} {mobile} retry={chat.retryNoReply} /></div>
  {/if}
{/snippet}
{#if creating}
  <BotCreateTopicDialog botId={chat.botId} message={creating} onclose={()=>creating=null} onopen={async id=>{
    creating=null
    await openBotView(chat.botId,{topic:id})
    await tick()
    chat.composer?.focusInput()
  }}/>
{/if}
    <BotMessageActions readonly={!!timeline.bot?.archived_at} onretry={chat.retry} onedit={chat.editLocal} ondelete={chat.deleteLocal} onraw={id => rawId = id} root={feedRoot} fileSessionId={timeline.fileLinkSession?.session_id} ontopic={chat.view.mode==='stream'?topicAction:undefined}
      entry={id => chat.failedLocal(id) ?? (chat.view.topic ? (chat.detail.root?.id===id ? chat.detail.root : chat.detail.entries.find(row=>row.id===id)) : timeline.entries.find(row => row.id === id))} bind:this={actions} onbookmark={chat.changeBookmark} ontodo={chat.changeTodo} oncontext={id => oncontext(id)} onquote={timeline.bot?.archived_at || chat.detail.topic?.status==='archived' ? undefined : chat.addQuote} />
    {#if chat.view.topic}
      {#key chat.view.topic}<BotTopicDetail bots={chat.bots} bind:this={chat.feed} {chat} {mobile} {bottomInset} bind:root={feedRoot} row={messageRow} {workflowRow} {noticeRow}/>{/key}
    {:else}
    <BotMessageFeed bind:this={chat.feed} bind:root={feedRoot} {timeline} rowKey={chat.rowKey} entries={chat.mainEntries.filter(chat.isEntryVisible)} {bottomInset} typing={chat.typing} highlighted={chat.highlighted && !chat.highlightedPath && timeline.entries.some(row => row.id === chat.highlighted) ? chat.highlighted : null}>
      {#snippet row(entry)}
        {#if entry.kind === 'trigger_group'}
          <BotTriggerEvent events={entry.events} {mobile} />
        {:else if entry.kind === 'peer_exchange'}
          <BotPeerExchange exchange={entry} botId={chat.botId} bots={chat.bots} {mobile} />
        {:else if 'content' in entry}
          {@render messageRow(entry)}
        {:else if entry.kind === 'workflow'}
          {@render workflowRow(entry)}
        {:else}
          {@render noticeRow(entry.notices)}
        {/if}
      {/snippet}
    </BotMessageFeed>
{/if}
