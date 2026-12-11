<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button/index.js'
  import { MessageResponse } from '$lib/components/ai-elements/message/index.js'
  import RetryMessageButton from '../chat/RetryMessageButton.svelte'
  import SharedFiles from '../chat/files/SharedFiles.svelte'
  import { fileActionButton, fileActionClass, type FileActionLook } from '../chat/files/fileActionButton'
  import SentSecrets from '../chat/SentSecrets.svelte'
  import UploadedFiles from '../chat/files/UploadedFiles.svelte'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import CircleIcon from 'phosphor-svelte/lib/CircleIcon'
  import { botBubbleClass, highlightableClass, userBubbleClass } from './messageBubble'
  import CoworkRequestCard from './CoworkRequestCard.svelte'
  import { isCoworkPrompt } from '$lib/coworkRequest'
  import { copyText } from '$lib/copyText'
  import { toast } from 'svelte-sonner'
  import BotQuoteBlock from './BotQuoteBlock.svelte'
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { parseUserInput } from '$lib/botQuote'
  import { splitAttachments } from '$lib/attachmentBlocks'
  import { openBotView } from '../../features/bots/topicRoute'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import WorkflowReferenceCard from '../../features/workflows/WorkflowReferenceCard.svelte'
  import { parseWorkflowReferences } from '../../features/workflows/reference'
  import type { WorkflowListItemView } from '../../api/types'
  import type { BotMessage } from '../../api/types'
  import BotTopicTag from './BotTopicTag.svelte'
  import BotInlineTopicCard from './BotInlineTopicCard.svelte'
  let {
    chat,
    entry,
    mobile,
    onmenu,
    onworkflowopen,
    ontodos,
    rawId,
    onhideraw,
    workflows,
  }: {
    chat: BotChatController
    entry: BotMessage
    mobile: boolean
    onmenu: (id: string, event: MouseEvent) => void
    onworkflowopen: (id: string) => void
    ontodos: () => void
    rawId: string | null
    onhideraw: () => void
    workflows: WorkflowListItemView[] | undefined
  } = $props()
  const timeline = $derived(chat.timeline)
  async function copyRaw(content: string) {
    if (await copyText(content)) toast.success($t('common.copied'))
    else toast.error($t('files.copyFailed'))
  }
  const quotableProps = { 'data-bot-quotable': '', tabindex: 0, role: 'article' } as const
  const parts = $derived(
    entry.kind === 'user_input'
      ? parseUserInput(entry.content)
      : { text: entry.content, quote: null, files: [], secrets: [], request: null },
  )
  const local = $derived(entry.id.startsWith("local:"))
  const pending = $derived(local && entry.status !== "failed")
  const pendingLabel = $derived(chat.posting(entry.id) ? 'chat.sendingShort' : 'state.queued')
  const request = $derived(parts.request)
  const fileSession = $derived(timeline.fileLinkSession?.session_id)
</script>

<!-- A long press on touch selects text, so touch rows always show this button.
     With a mouse it appears while its message is hovered or keyboard-focused, and while its menu is open.
     On desktop a pending message keeps the button's space so the row does not move once the message is saved. -->
{#snippet menuButton(id: string)}
  <Button
    variant="ghost"
    size="icon-sm"
    aria-haspopup="menu"
    aria-label={$t('bots.messageActions')}
    inert={pending}
    aria-hidden={pending}
    class={[
      'shrink-0 self-end text-muted-foreground [.mobile-shell_&]:size-11 [.mobile-shell_&]:opacity-100 opacity-0 transition-opacity focus-visible:opacity-100 aria-expanded:opacity-100 pointer-coarse:opacity-100 group-hover/entry:opacity-100 group-has-focus-visible/entry:opacity-100',
      pending && 'invisible',
    ]}
    onclick={(event: MouseEvent) => onmenu(id, event)}
  >
    <DotsThreeVerticalIcon weight="bold" />
  </Button>
{/snippet}

<!-- Mobile shows a pending message's state in the menu button's slot. -->
{#snippet pendingMark()}
  <span
    role="img"
    aria-label={$t(pendingLabel)}
    title={$t(pendingLabel)}
    class="inline-flex size-11 shrink-0 items-center justify-center self-end text-muted-foreground/40"
  >
    <CircleIcon class="size-3" />
  </span>
{/snippet}

{#snippet todoButton()}
  <button
    type="button"
    class={[
      'inline-flex shrink-0 items-center justify-center self-end rounded-item text-primary outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring',
      mobile ? 'min-h-11 min-w-11 gap-1 text-xs font-medium' : 'size-7',
    ]}
    aria-label={$t('bots.todos')}
    title={$t('bots.todos')}
    onclick={async () => {
      const topic = entry.root_topic ?? entry.topics?.[0]
      if (!chat.view.topic && topic) await openBotView(chat.botId, { topic: topic.id })
      ontodos()
    }}
  >
    {#if mobile}<span aria-hidden="true">●</span>{$t('bots.todos')}
    {:else}<span class="size-2 rounded-full bg-current"></span>{/if}
  </button>
{/snippet}

<!-- A file's menu looks like its download action and always shows; image tiles keep their own reveal. -->
{#snippet fileMenuButton(id: string, look: FileActionLook)}
  <Button
    {...fileActionButton}
    class={fileActionClass[look]}
    aria-haspopup="menu"
    aria-label={$t('bots.messageActions')}
    onclick={(event: MouseEvent) => onmenu(id, event)}
  >
    <DotsThreeVerticalIcon weight="bold" />
  </Button>
{/snippet}

<div
  class={[
    'flex gap-1 transition-opacity duration-150',
    entry.kind === 'user_input' ? 'justify-end' : 'justify-start',
    pending || timeline.isPending(entry.id) ? 'opacity-60' : '',
  ]}
  aria-busy={pending || timeline.isPending(entry.id)}
>
  {#if !mobile && entry.kind === 'user_input'}{@render menuButton(
      entry.id,
    )}{#if entry.todo?.state === 'open'}{@render todoButton()}{/if}{/if}
  {#if entry.status === 'failed' && entry.kind === 'user_input'}
    <div class="mt-1.5 self-start max-md:mt-0">
      <RetryMessageButton reason={entry.failure?.summary} disabled={chat.retrying.includes(entry.id)} onclick={() => void chat.retry(entry.id)} />
    </div>
  {/if}
  <div class="max-w-[90%] [.mobile-shell_&]:max-w-[86%] min-w-0 space-y-2">
    {#if parts.secrets.length}
      <SentSecrets
        secrets={parts.secrets}
        class={parts.text ? undefined : highlightableClass}
        {...!parts.text ? quotableProps : {}}
      />
    {/if}
    {#if parts.files.length && !request}
      <UploadedFiles
        files={parts.files}
        class={parts.text ? undefined : highlightableClass}
        {...!parts.text ? quotableProps : {}}
      />
    {/if}
    {#if entry.kind === 'bot_reply'}
      {#each splitAttachments(entry.content) as part}
        {#if part.kind === 'text'}
          <MessageResponse
            content={part.text}
            markdown={part.markdown ?? true}
            sessionId={timeline.fileLinkSession?.session_id}
            linkBase={timeline.fileLinkSession?.workspace
              ? `${timeline.fileLinkSession.workspace.replace(/\/+$/, '')}/`
              : null}
            class="size-auto {botBubbleClass} {highlightableClass} break-words [&_code]:bg-background [&_th]:bg-background [&_[data-code-block]]:bg-background"
            {...quotableProps}
            data-bot-quote-source
          />
        {:else if fileSession}
          <SharedFiles
            paths={part.paths}
            sessionId={fileSession}
            highlighted={chat.highlighted === entry.id ? chat.highlightedPath : null}
            itemProps={(file) => ({ ...quotableProps, 'data-bot-file-path': file.path })}
          >
            {#snippet itemActions(look: FileActionLook)}{@render fileMenuButton(entry.id, look)}{/snippet}
          </SharedFiles>
        {/if}
      {/each}
    {:else if request}
      <CoworkRequestCard
        {request}
        files={parts.files}
        botName={timeline.bot?.name ?? ''}
        class={highlightableClass}
        {...quotableProps}
        data-cowork-request
      />
      {#if rawId === entry.id}
        <section class="min-w-0 rounded-item border border-dashed bg-surface p-3 text-xs text-muted-foreground">
          <header class="mb-2 flex flex-wrap items-center gap-2">
            <span class="mr-auto">{$t('bots.coworkRequest.rawTitle')}</span>
            <Button size="sm" variant="ghost" onclick={() => void copyRaw(entry.content)}>{$t('common.copy')}</Button>
            <Button size="sm" variant="ghost" onclick={onhideraw}>{$t('bots.coworkRequest.hideRaw')}</Button>
          </header>
          <pre
            class="max-h-[260px] overflow-auto whitespace-pre-wrap [overflow-wrap:anywhere] font-mono">{#each entry.content.split(/(<\/?(?:cowork_request|external_message|owner_instruction|instructions|user_uploads?)\b)/g) as token, i}{#if i % 2}<span
                  class="text-primary">{token}</span
                >{:else}{token}{/if}{/each}</pre>
        </section>
      {/if}
    {:else if parts.text}
      <div class="{userBubbleClass} {highlightableClass} space-y-2 text-sm leading-6" {...quotableProps}>
        {#if parts.quote}
          {@const current = parts.quote}
          {@const target = current.messageId}
          <BotQuoteBlock
            quote={current}
            speaker={chat.quoteSpeaker(current)}
            image={chat.quoteImage(current)}
            missing={chat.missingQuotes.includes(target)}
            busy={chat.jumping === target}
            onjump={() => void chat.jumpTo(target, current.kind === 'file' ? current.path : null)}
          />
        {/if}
        {#if isCoworkPrompt(parts.text)}
          <p class="whitespace-pre-wrap [overflow-wrap:anywhere]" data-bot-quote-source>{parts.text}</p>
        {:else}
          {#each parseWorkflowReferences(parts.text) as part}
            {#if part.kind === 'workflow'}
              <WorkflowReferenceCard
                workflowId={part.workflow.workflow_id}
                title={part.workflow.title}
                workflow={workflows?.find((item) => item.workflow_id === part.workflow.workflow_id)}
                onopen={onworkflowopen}
              />
            {:else if part.text.trim()}
              <MessageResponse content={part.text} markdown variant="user" data-bot-quote-source />
            {/if}
          {/each}
        {/if}
      </div>
    {/if}
    {#if entry.status === 'failed' && entry.failure}
      {#if entry.failure.detail}
        <details class="break-words text-xs text-destructive">
          <summary class="cursor-pointer">{entry.failure.summary} · {$t('failure.details')}</summary>
          <pre class="max-h-48 overflow-auto whitespace-pre-wrap py-2">{entry.failure.detail}</pre>
        </details>
      {:else}
        <p class="break-words text-xs text-destructive">{entry.failure.summary}</p>
      {/if}
    {/if}
    <div
      class={[
        '-mt-1 flex flex-wrap items-center gap-2 text-xs text-muted-foreground',
        entry.kind === 'user_input' ? 'justify-end' : 'justify-start',
      ]}
      data-bot-message-meta
    >
      {#if mobile && entry.todo?.state === 'open'}
        {@render todoButton()}
      {/if}
      {#if entry.bookmarked_at}<BookmarkSimpleIcon size={12} weight="fill" /><span class="sr-only">{$t('bots.bookmarked')}</span>{/if}
      {#if !pending}<MessageTime value={entry.created_at} />
      {:else if !mobile}<span class="px-1">{$t(pendingLabel)}</span>{/if}
      {#if chat.view.mode === 'stream'}{#each entry.topics ?? [] as topic (topic.id)}
          {#if topic.id !== entry.root_topic?.id}<BotTopicTag botId={chat.botId} {topic} message={entry.id} />{/if}
        {/each}{/if}
      {#if mobile}{#if pending}{@render pendingMark()}{:else}{@render menuButton(entry.id)}{/if}{/if}
    </div>
    {#if entry.root_topic && chat.view.mode === 'stream'}
      <div class={['flex', entry.kind === 'user_input' && 'justify-end']}>
        <BotInlineTopicCard topic={entry.root_topic} />
      </div>
    {/if}
  </div>
  {#if entry.status === 'failed' && entry.kind === 'bot_reply'}
    <div class="mt-1.5 self-start max-md:mt-0">
      <RetryMessageButton reason={entry.failure?.summary} disabled={chat.retrying.includes(entry.id)} onclick={() => void chat.retry(entry.id)} />
    </div>
  {/if}
  {#if !mobile && entry.kind === 'bot_reply' && entry.todo?.state === 'open'}
    {@render todoButton()}
  {/if}
  {#if !mobile && entry.kind === 'bot_reply'}{@render menuButton(entry.id)}{/if}
</div>
