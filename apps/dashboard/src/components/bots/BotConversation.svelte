<script lang="ts">
  import { compareBotEntries } from '$lib/botTimeline.svelte'
  import BotNoReplyNotice from './BotNoReplyNotice.svelte'
  import BotMessageFeed from './BotMessageFeed.svelte'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button/index.js'
  import { MessageResponse } from '$lib/components/ai-elements/message/index.js'
  import RetryMessageButton from '../chat/RetryMessageButton.svelte'
  import SharedFiles from '../chat/files/SharedFiles.svelte'
  import { fileActionButton, fileActionClass, type FileActionLook } from '../chat/files/fileActionButton'
  import SentSecrets from '../chat/SentSecrets.svelte'
  import UploadedFiles from '../chat/files/UploadedFiles.svelte'
  import { parseUploadMessage } from '$lib/uploads/message'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import { botBubbleClass, highlightableClass, userBubbleClass } from './messageBubble'
  import BotMessageActions from './BotMessageActions.svelte'
  import BotQuoteBlock from './BotQuoteBlock.svelte'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { parseQuotedMessage } from '$lib/botQuote'
  import { splitAttachments } from '$lib/attachmentBlocks'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import WorkflowReferenceCard from '../../features/workflows/WorkflowReferenceCard.svelte'
  import { parseWorkflowReferences } from '../../features/workflows/reference'
  import { createQuery } from '@tanstack/svelte-query'
  import { useDeviceRuntime } from '../../device/context'
  import { botWorkflowsQuery } from '../../features/workflows/queries'
  let { chat, oncontext, onworkflowopen, ontodos, bottomInset = 0, mobile = false }: {chat: BotChatController; bottomInset?: number; mobile?: boolean; oncontext:(id:string)=>void; onworkflowopen:(id:string)=>void; ontodos:()=>void} = $props()
  const timeline = $derived(chat.timeline)
  let feedRoot = $state<HTMLElement>()
  let actions = $state<BotMessageActions>()
  const quotableProps = { 'data-bot-quotable': '', tabindex: 0, role: 'article' } as const
  const device = useDeviceRuntime()
  const workflows = createQuery(() => botWorkflowsQuery(device, chat.botId), () => device.queryClient)

</script>
<!-- A long press on touch selects text, so touch rows always show this button.
     With a mouse it appears while its message is hovered or keyboard-focused, and while its menu is open. -->
{#snippet menuButton(id: string)}
  <Button variant="ghost" size="icon-sm" aria-haspopup="menu" aria-label={$t('bots.messageActions')}
    class="shrink-0 self-end text-muted-foreground [.mobile-shell_&]:size-11 [.mobile-shell_&]:opacity-100 opacity-0 transition-opacity focus-visible:opacity-100 aria-expanded:opacity-100 pointer-coarse:opacity-100 group-hover/entry:opacity-100 group-has-focus-visible/entry:opacity-100"
    onclick={(event: MouseEvent) => actions?.openMenu(id, event)}><DotsThreeVerticalIcon weight="bold" /></Button>
{/snippet}

{#snippet todoButton()}
  <button type="button" class={['inline-flex shrink-0 items-center justify-center self-end rounded-item outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring',
    mobile ? 'min-h-11 min-w-11 gap-1 text-xs font-medium text-primary' : 'size-7']}
    aria-label={$t('bots.todos')} title={$t('bots.todos')} onclick={ontodos}>
    {#if mobile}<span aria-hidden="true">●</span>{$t('bots.todos')}
    {:else}<span class="size-2 rounded-full bg-primary"></span>{/if}
  </button>
{/snippet}

<!-- A file's menu looks like its download action and always shows; image tiles keep their own reveal. -->
{#snippet fileMenuButton(id: string, look: FileActionLook)}
  <Button {...fileActionButton} class={fileActionClass[look]} aria-haspopup="menu" aria-label={$t('bots.messageActions')}
    onclick={(event: MouseEvent) => actions?.openMenu(id, event)}><DotsThreeVerticalIcon weight="bold" /></Button>
{/snippet}

    <BotMessageActions root={feedRoot} fileSessionId={timeline.fileLinkSession?.session_id} entry={id => timeline.entries.find(row => row.id === id)} bind:this={actions} ontodo={chat.changeTodo} oncontext={id => oncontext(id)} onquote={quote => void chat.addQuote(quote)} />
    <BotMessageFeed bind:this={chat.feed} bind:root={feedRoot} {timeline} {bottomInset} typing={chat.typing} highlighted={chat.highlighted && !chat.highlightedPath && timeline.entries.some(row => row.id === chat.highlighted) ? chat.highlighted : null}>
      {#snippet row(entry)}
        {#if 'content' in entry}
          {@const quoted = entry.kind === 'user_input' ? parseQuotedMessage(entry.content) : { text: entry.content, quote: null }}
          {@const parts = entry.kind === 'user_input' ? { ...parseUploadMessage(quoted.text), quote: quoted.quote } : { ...quoted, files: [], secrets: [] }}
          {@const fileSession = timeline.fileLinkSession?.session_id}
          <div class={['flex gap-1', entry.kind === 'user_input' ? 'justify-end' : 'justify-start', timeline.isPending(entry.id) ? 'opacity-60' : '']} aria-busy={timeline.isPending(entry.id)}>
            {#if !mobile && entry.kind === 'user_input'}{@render menuButton(entry.id)}{#if entry.todo?.state === 'open'}{@render todoButton()}{/if}{/if}
            {#if entry.status === 'failed' && entry.kind === 'user_input'}
              <div class="mt-1.5 self-start max-md:mt-0">
                <RetryMessageButton disabled={chat.retrying.includes(entry.id)} onclick={() => void chat.retry(entry.id)} />
              </div>
            {/if}
            <div class="max-w-[90%] [.mobile-shell_&]:max-w-[86%] min-w-0 space-y-2">
              {#if parts.secrets.length}
                <SentSecrets secrets={parts.secrets} class={parts.text ? undefined : highlightableClass} {...(!parts.text ? quotableProps : {})} />
              {/if}
              {#if parts.files.length}
                <UploadedFiles files={parts.files} class={parts.text ? undefined : highlightableClass} {...(!parts.text ? quotableProps : {})} />
              {/if}
              {#if entry.kind === 'bot_reply'}
                {#each splitAttachments(entry.content) as part}
                  {#if part.kind === 'text'}
                    <MessageResponse
                      content={part.text}
                      markdown
                      sessionId={timeline.fileLinkSession?.session_id}
                      linkBase={timeline.fileLinkSession?.workspace ? `${timeline.fileLinkSession.workspace.replace(/\/+$/, '')}/` : null}
                      class="size-auto {botBubbleClass} {highlightableClass} break-words [&_code]:bg-background [&_th]:bg-background [&_[data-code-block]]:bg-background"
                      {...quotableProps}
                      data-bot-quote-source
                    />
                  {:else if fileSession}
                    <SharedFiles paths={part.paths} sessionId={fileSession} highlighted={chat.highlighted === entry.id ? chat.highlightedPath : null}
                      itemProps={file => ({ ...quotableProps, 'data-bot-file-path': file.path })}>
                      {#snippet itemActions(look: FileActionLook)}{@render fileMenuButton(entry.id, look)}{/snippet}
                    </SharedFiles>
                  {/if}
                {/each}
              {:else if parts.text}
                <div class="{userBubbleClass} {highlightableClass} space-y-2 text-sm leading-6" {...quotableProps}>
                  {#if parts.quote}
                    {@const current = parts.quote}
                    {@const target = current.messageId}
                    <BotQuoteBlock quote={current} speaker={chat.quoteSpeaker(current)} image={chat.quoteImage(current)} missing={chat.missingQuotes.includes(target)} busy={chat.jumping === target} onjump={() => void chat.jumpTo(target, current.kind === 'file' ? current.path : null)} />
                  {/if}
                  {#each parseWorkflowReferences(parts.text) as part}
                    {#if part.kind === 'workflow'}
                      <WorkflowReferenceCard workflowId={part.workflow.workflow_id} title={part.workflow.title} workflow={workflows.data?.find(item => item.workflow_id === part.workflow.workflow_id)} onopen={onworkflowopen} />
                    {:else if part.text.trim()}
                      <p class="whitespace-pre-wrap [overflow-wrap:anywhere]" data-bot-quote-source>{part.text.trim()}</p>
                    {/if}
                  {/each}
                </div>
              {/if}
              <div class={['-mt-1 flex items-center gap-2 text-xs text-muted-foreground', entry.kind === 'user_input' ? 'justify-end' : 'justify-start']} data-bot-message-meta>
                {#if mobile && entry.todo?.state === 'open'}
                  {@render todoButton()}
                {/if}
                <MessageTime value={entry.created_at} />
                {#if mobile}{@render menuButton(entry.id)}{/if}
              </div>
            </div>
            {#if entry.status === 'failed' && entry.kind === 'bot_reply'}
              <div class="mt-1.5 self-start max-md:mt-0">
                <RetryMessageButton disabled={chat.retrying.includes(entry.id)} onclick={() => void chat.retry(entry.id)} />
              </div>
            {/if}
            {#if !mobile && entry.kind === 'bot_reply' && entry.todo?.state === 'open'}
              {@render todoButton()}
            {/if}
            {#if !mobile && entry.kind === 'bot_reply'}{@render menuButton(entry.id)}{/if}
          </div>
          {#if mobile && chat.retryErrors[entry.id]}
            <p role="alert" class="mt-1 text-13 text-destructive">{chat.retryErrors[entry.id]}</p>
          {/if}
        {:else if entry.kind === 'workflow'}
          <div class="flex justify-start">
            <div class="w-full max-w-sm space-y-1">
              <WorkflowReferenceCard workflowId={entry.workflow_id} title={entry.title} workflow={workflows.data?.find(item => item.workflow_id === entry.workflow_id)} onopen={onworkflowopen} />
              <div class="flex justify-start px-1 text-xs text-muted-foreground"><MessageTime value={entry.created_at} /></div>
            </div>
          </div>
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
