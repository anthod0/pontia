<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button/index.js'
  import { MessageResponse } from '$lib/components/ai-elements/message/index.js'
  import BotSendFailure from './BotSendFailure.svelte'
  import type BotMessageActions from './BotMessageActions.svelte'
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
  import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon'
  import { replyThreshold, swipeReply } from '$lib/mobile/gestures'
  import { entryQuote, parseUserInput } from '$lib/botQuote'
  import TriggerCard from '../../features/triggers/TriggerCard.svelte'
  import ConnectApps from '../../pages/mcp/ConnectApps.svelte'
  import { splitBotReply } from '$lib/attachmentBlocks'
  import { openBotView } from '../../features/bots/topicRoute'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import WorkflowReferenceCard from '../../features/workflows/WorkflowReferenceCard.svelte'
  import UserMessageBody from '../chat/UserMessageBody.svelte'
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
    onmenu: ReturnType<typeof BotMessageActions>['openMenu']
    onworkflowopen: (id: string) => void
    ontodos: () => void
    rawId: string | null
    onhideraw: () => void
    workflows: WorkflowListItemView[] | undefined
  } = $props()
  const origin = $derived({ bot_id: chat.botId, topic_id: chat.view.topic ?? undefined })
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
  const failed = $derived(entry.status === 'failed' || (local && chat.sendStatus(entry.id).retrying))
  const pending = $derived(local && entry.status !== "failed")
  const pendingLabel = $derived(chat.posting(entry.id) ? 'chat.sendingShort' : 'state.queued')
  const request = $derived(parts.request)
  const fileSession = $derived(timeline.fileLinkSession?.session_id)
  const quotable = $derived(!timeline.bot?.archived_at && !local && entry.status === 'normal' && chat.detail.topic?.status !== 'archived')
  const canReply = $derived(mobile && quotable)
  function quoteImage(path: string) {
    const quote = entryQuote(entry, null, path)
    if (quote) void chat.addQuote(quote)
  }
  let distance = $state(0)
  const ready = $derived(distance >= replyThreshold)
  const offset = $derived(ready ? replyThreshold + Math.min(14, (distance - replyThreshold) * 0.2) : distance)
  function attachReply(node: HTMLElement) {
    return swipeReply(node, {
      move: value => distance = value,
      reply: () => void chat.addQuote(entryQuote(entry)!),
    })
  }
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
  {@attach canReply ? attachReply : undefined}
  style:translate={offset ? `-${offset}px 0` : undefined}
  class={['flex gap-1', canReply && 'relative', canReply && !offset && 'motion-safe:transition-transform', entry.kind === 'user_input' ? 'justify-end' : 'justify-start']}
  aria-busy={pending || timeline.isPending(entry.id)}
>
  {#if offset}
    <span aria-hidden="true"
      class={['pointer-events-none absolute right-0 top-1/2 motion-safe:transition-[color,scale]', ready ? 'scale-110 text-primary' : 'text-muted-foreground']}
      style:translate={`${offset - 10}px -50%`}
      style:opacity={Math.min(1, distance / replyThreshold)}>
      <ArrowBendUpLeftIcon size={20} weight="bold" />
    </span>
  {/if}
  {#if !mobile && entry.kind === 'user_input'}{@render menuButton(
      entry.id,
    )}{#if entry.todo?.state === 'open'}{@render todoButton()}{/if}{/if}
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
        sessionId={fileSession}
        class={parts.text ? undefined : highlightableClass}
        {...!parts.text ? quotableProps : {}}
      />
    {/if}
    {#if entry.kind === 'bot_reply'}
      {#each splitBotReply(entry.content) as part}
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
        {:else if part.kind === 'trigger'}
          <TriggerCard kind={part.source.kind} note={part.note} {origin} />
        {:else if part.kind === 'apps'}
          <ConnectApps entries={part.entries} {origin} />
        {:else if fileSession}
          <SharedFiles
            paths={part.paths}
            onquote={quotable ? quoteImage : undefined}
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
        sessionId={fileSession}
        botName={timeline.bot?.name ?? ''}
        class={highlightableClass}
        {...quotableProps}
        data-cowork-request
      />
      {#if request.ownerNote}
        <div class="{userBubbleClass} {highlightableClass} text-sm leading-[1.85]" {...quotableProps}>
          <UserMessageBody content={request.ownerNote} message="" quoteSource />
        </div>
      {/if}
      {#if rawId === entry.id}
        <section class="min-w-0 rounded-item border border-dashed bg-surface p-3 text-xs text-muted-foreground">
          <header class="mb-2 flex flex-wrap items-center gap-2">
            <span class="mr-auto">{$t('bots.coworkRequest.rawTitle')}</span>
            <Button size="sm" variant="ghost" onclick={() => void copyRaw(entry.content)}>{$t('common.copy')}</Button>
            <Button size="sm" variant="ghost" onclick={onhideraw}>{$t('bots.coworkRequest.hideRaw')}</Button>
          </header>
          <pre
            class="max-h-[260px] overflow-auto whitespace-pre-wrap [overflow-wrap:anywhere] font-mono">{#each entry.content.split(/(<\/?(?:source|instructions|user_uploads?)\b)/g) as token, i}{#if i % 2}<span
                  class="text-primary">{token}</span
                >{:else}{token}{/if}{/each}</pre>
        </section>
      {/if}
    {:else if parts.text}
      <div class="{userBubbleClass} {highlightableClass} space-y-2 text-sm leading-[1.85]" {...quotableProps}>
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
          <UserMessageBody content={parts.text} message={entry.content} quoteSource />
        {:else}
          <UserMessageBody content={parts.text} message={entry.content} quoteSource>
            {#snippet workflow(reference)}
              <WorkflowReferenceCard workflowId={reference.workflow_id} title={reference.title} workflow={workflows?.find(item => item.workflow_id === reference.workflow_id)} onopen={onworkflowopen} />
            {/snippet}
          </UserMessageBody>
        {/if}
      </div>
    {/if}
    {#if !failed || entry.bookmarked_at || (chat.view.mode === 'stream' && entry.topics?.length) || (mobile && entry.todo?.state === 'open')}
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
        {#if !failed && !pending}<MessageTime value={entry.created_at} />
        {:else if !failed && !mobile}<span class="px-1">{$t(pendingLabel)}</span>{/if}
        {#if chat.view.mode === 'stream'}{#each entry.topics ?? [] as topic (topic.id)}
            {#if topic.id !== entry.root_topic?.id}<BotTopicTag variant="stream" botId={chat.botId} {topic} message={entry.id} />{/if}
          {/each}{/if}
        {#if mobile && !failed}{#if pending}{@render pendingMark()}{:else}{@render menuButton(entry.id)}{/if}{/if}
      </div>
    {/if}
    {#if entry.root_topic && chat.view.mode === 'stream'}
      <div class={['flex', entry.kind === 'user_input' && 'justify-end']}>
        <BotInlineTopicCard topic={entry.root_topic} />
      </div>
    {/if}
  </div>
  {#if !mobile && entry.kind === 'bot_reply' && entry.todo?.state === 'open'}
    {@render todoButton()}
  {/if}
  {#if !mobile && entry.kind === 'bot_reply'}{@render menuButton(entry.id)}{/if}
</div>

{#if failed && !timeline.bot?.archived_at}
  <BotSendFailure {chat} {entry} {mobile} {onmenu}>
    {#snippet menu()}{@render menuButton(entry.id)}{/snippet}
  </BotSendFailure>
{/if}
