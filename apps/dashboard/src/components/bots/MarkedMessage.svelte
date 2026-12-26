<script lang="ts" module>
  export type FileLinkSession = { session_id: string; workspace: string | null } | null
  export type Mark = 'todo' | 'resolved' | 'bookmark'
</script>
<script lang="ts">
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import MobileSwipeRow from '$lib/mobile/MobileSwipeRow.svelte'
  import SharedImageViewer from '../chat/SharedImageViewer.svelte'
  import UserMessageBody from '../chat/UserMessageBody.svelte'
  import { tick, type Snippet } from 'svelte'
  import { fade } from 'svelte/transition'
  import { toast } from 'svelte-sonner'
  import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon'
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon'
  import ChatsTeardropIcon from 'phosphor-svelte/lib/ChatsTeardropIcon'
  import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon'
  import CircleIcon from 'phosphor-svelte/lib/CircleIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import CrosshairSimpleIcon from 'phosphor-svelte/lib/CrosshairSimpleIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import PaperclipIcon from 'phosphor-svelte/lib/PaperclipIcon'
  import QuotesIcon from 'phosphor-svelte/lib/QuotesIcon'
  import { MessageResponse } from '$lib/components/ai-elements/message'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { Button } from '$lib/components/ui/button'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import { attachedPaths, attachedFile, splitAttachments } from '$lib/attachmentBlocks'
  import { messageText, parseUserInput, todoSummary, quoteText } from '$lib/botQuote'
  import { copyText } from '$lib/copyText'
  import { currentLocale, t } from '$lib/i18n'
  import type { Bot, BotMessage } from '../../api/types'
  import CoworkRequestCard from './CoworkRequestCard.svelte'
  import QuoteThumbnail from './QuoteThumbnail.svelte'
  import { isImagePath } from '$lib/downloads/localFilePath'
  import SentSecrets from '../chat/SentSecrets.svelte'
  import BotAvatar from './BotAvatar.svelte'
  import BotTopicTag from './BotTopicTag.svelte'

  let { bot, item, mark, expandedRowId = $bindable(null), showTopics = true, overview = false, fileLinkSession, onstate, onjump, onreply, onquote, oncontext, inlineReply, onremovebookmark }: {
    bot: Bot
    item: BotMessage
    mark: Mark
    expandedRowId?: string | null
    showTopics?: boolean
    overview?: boolean
    fileLinkSession?: FileLinkSession
    onstate: () => void | Promise<void>
    onjump: () => void
    onreply?: () => void
    onquote: () => void
    oncontext: () => void
    inlineReply?: Snippet
    onremovebookmark?: () => void | Promise<void>
  } = $props()
  const id = $props.id()
  const expanded = $derived(expandedRowId === id)
  let viewerOpen = $state(false)
  let viewerIndex = $state<number>()
  let footerMounted = $state(false)
  let pending = $state(false)
  let row: HTMLElement
  let header: HTMLButtonElement
  const user = $derived(item.kind === 'user_input' ? parseUserInput(item.content) : null)
  const author = $derived(user ? $t('bots.you') : bot.name)
  const files = $derived(user?.files ?? attachedPaths(item.content).map(attachedFile))
  const images = $derived(fileLinkSession ? files.filter(file => isImagePath(file.path)) : [])
  const summaryFiles = $derived(fileLinkSession ? files.filter(file => !isImagePath(file.path)) : files)
  const imageLimit = 3
  const linkBase = $derived(fileLinkSession?.workspace ? fileLinkSession.workspace.replace(/\/+$/, '') + '/' : null)
  const done = $derived(mark === 'resolved' && item.todo?.state === 'done' ? item.todo : null)
  const bookmark = $derived(mark === 'bookmark')
  const openTodo = $derived(item.todo?.state === 'open')
  const status = $derived($t(bookmark ? 'bots.removeBookmark' : done ? (overview ? 'bots.reopen' : 'bots.undoDone') : 'bots.cancelTodo'))
  const locate = $derived($t('bots.locateInChat', {name: author, time: new Date(item.created_at).toLocaleString($currentLocale)}))
  const expandedButtonClass = 'aria-expanded:not-hover:bg-transparent aria-expanded:not-hover:text-muted-foreground'
  const actionClass = 'px-1 text-muted-foreground touch-target:h-11 touch-target:text-13 touch-target:@max-[21rem]/actions:px-0.5 touch-target:@max-[21rem]/actions:gap-0.5 touch-target:@max-[21rem]/actions:text-xs'
  const primaryActionClass = actionClass + ' touch-target:@max-[32rem]/actions:min-w-11'
  const iconClass = 'size-3.5 touch-target:size-4'
  const toolbarIcon = 'size-8 p-0 text-muted-foreground touch-target:size-11'
  const iconButtonClass = 'size-6 p-0 text-muted-foreground touch-target:size-11'
  const secondaryActions = $derived([
    { label: $t('bots.context'), icon: ChatsTeardropIcon, run: oncontext },
    { label: $t('common.copy'), icon: CopyIcon, run: copy },
    ...(bot.archived_at ? [] : [{ label: $t('bots.quote'), icon: QuotesIcon, run: onquote }]),
  ])

  async function change(action: () => void | Promise<void>) {
    if (pending) return
    pending = true
    try {
      await action()
    } finally {
      pending = false
    }
  }

  function changeMark() {
    return change(onremovebookmark ?? onstate)
  }

  async function toggle() {
    if (!expanded && document.getSelection()?.toString()) return
    expandedRowId = expanded ? null : id
    if (!overview && expanded) footerMounted = true
    if (!expanded) {
      await tick()
      header.focus({ preventScroll: true })
      row.scrollIntoView({ block: 'nearest' })
    }
  }

  async function copy() {
    if (await copyText(messageText(item))) toast.success($t('common.copied'), { duration: 1500 })
    else toast.error($t('files.copyFailed'), { duration: 6000 })
  }
</script>

{#snippet content()}
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<article bind:this={row} out:fade={{duration:180}} class="marked-row relative mt-0.5 rounded-item py-2.5 pr-2 pl-2.5 touch-target:pr-1.5 touch-target:pb-3 touch-target:pl-3"
  class:expanded class:overview class:panel={!overview}
  onclick={event => { if (!expanded && event.target instanceof Element && !event.target.closest('button,a')) void toggle() }}>
  {#if !overview}
    <Tooltip.Provider delayDuration={120}>
      <Tooltip.Root>
        <Tooltip.Trigger type="button" class="group/completion active:scale-95 absolute top-2 left-1.5 grid size-7 cursor-pointer place-items-center rounded-full touch-target:top-0 touch-target:left-0 touch-target:size-11"
          aria-label={status} disabled={pending || !!bot.archived_at} onclick={changeMark}>
          {#if bookmark}
            <BookmarkSimpleIcon weight="fill" class="size-5 text-muted-foreground group-hover/completion:hidden group-focus-visible/completion:hidden" aria-hidden="true"/>
            <BookmarkSimpleIcon class="hidden size-5 text-primary group-hover/completion:block group-focus-visible/completion:block" aria-hidden="true"/>
          {:else if done}
            <CheckCircleIcon class="size-5 text-primary" aria-hidden="true"/>
          {:else}
            <CircleIcon class="size-5 text-muted-foreground/90 group-hover/completion:hidden group-focus-visible/completion:hidden" aria-hidden="true"/>
            <CheckCircleIcon class="hidden size-5 text-primary group-hover/completion:block group-focus-visible/completion:block" aria-hidden="true"/>
          {/if}
        </Tooltip.Trigger>
        <Tooltip.Content side="top" align="start" sideOffset={5} class="text-sm font-medium">{status}</Tooltip.Content>
      </Tooltip.Root>
    </Tooltip.Provider>
  {/if}
  <div class="flex items-start">
    <button bind:this={header} type="button" aria-expanded={expanded} aria-controls={id} onclick={toggle}
      aria-label={expanded ? $t('bots.showLess') : undefined} title={expanded ? $t('bots.showLess') : undefined}
      class="block w-full min-w-0 cursor-pointer rounded-item text-left select-text">
      <span class={["flex min-h-6 min-w-0 items-center gap-1 text-xs text-muted-foreground touch-target:text-13", !overview && "pr-16 touch-target:pr-18"]}>
        {#if !user}<BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-4"/>{/if}
        <span class="font-medium text-foreground">{author}</span> · <MessageTime value={item.created_at} class="px-0"/>
        {#if done}<span class="truncate">· {done.by === 'user' ? $t('bots.resolvedByYou') : $t('bots.closedByBot',{name:bot.name})} <time datetime={done.at}>{new Date(done.at).toLocaleTimeString($currentLocale,{hour:'2-digit',minute:'2-digit'})}</time></span>{/if}
        {#if overview && bookmark && openTodo}<span class="inline-flex items-center gap-1 text-primary"><CircleIcon size={12}/>{$t('bots.todos')}</span>
        {:else if !bookmark && item.bookmarked_at}<BookmarkSimpleIcon size={12} weight="fill" aria-label={$t('bots.bookmarks')}/>{/if}
        {#if expanded}<CaretUpIcon class="ml-auto size-4 shrink-0 text-foreground" aria-hidden="true"/>{/if}
      </span>
      {#if !expanded}<span class="line-clamp-3 text-13 leading-5 [overflow-wrap:anywhere] touch-target:text-15 touch-target:leading-[22px]">{todoSummary(item)}</span>{/if}
    </button>
    {#if !overview}
      <Button variant="ghost" size="xs" class={[actionClass, 'absolute top-1.5 right-1 h-8 touch-target:top-0 touch-target:right-0']} aria-label={locate} title={locate} onclick={onjump}>
        <CrosshairSimpleIcon class={iconClass}/>{$t('bots.locateShort')}
      </Button>
    {:else if !expanded}
      <Button variant="ghost" size="xs" class={iconButtonClass} aria-label={$t('bots.showMore')} title={$t('bots.showMore')}
        aria-controls={id} aria-expanded={false} onclick={toggle}>
        <CaretDownIcon class={iconClass}/>
      </Button>
    {/if}
  </div>
  <div id={id} class="min-w-0 text-13 leading-5 [overflow-wrap:anywhere] touch-target:text-15 touch-target:leading-[22px]">
    {#if expanded}
      {#if user}
        {#if user.request}<CoworkRequestCard class="border-0 bg-transparent" request={user.request} files={[]} botName={bot.name}/>
        {:else}
          {#if user.quote}
            <blockquote class="mb-1 whitespace-pre-wrap text-muted-foreground">
              <span class="font-medium">{user.quote.kind === 'message' && user.quote.speaker === 'User' ? $t('bots.you') : bot.name}</span>
              {quoteText(user.quote)}
            </blockquote>
          {/if}
          {#if user.secrets.length}<SentSecrets secrets={user.secrets}/>{/if}
          <UserMessageBody content={user.text} message={item.content} />
        {/if}
      {:else}
        {#each splitAttachments(item.content) as part}
          {#if part.kind === 'text'}
            <MessageResponse class={!overview ? "flow-root h-auto overflow-visible" : undefined} content={part.text} markdown={part.markdown ?? true} variant="context" sessionId={fileLinkSession?.session_id} {linkBase} />
          {/if}
        {/each}
      {/if}
    {/if}
    {#if fileLinkSession && images.length}
      <div class="mt-1.5 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
        {#each expanded ? images : images.slice(0, imageLimit) as file, index}
          <button type="button" class="cursor-zoom-in rounded-item focus-visible:ring-2 focus-visible:ring-ring"
            aria-label={$t('files.enlargeNamed', { name: file.name })}
            onclickcapture={event => {
              event.stopPropagation()
              viewerIndex = index
              viewerOpen = true
            }}>
            <QuoteThumbnail lazy sessionId={fileLinkSession.session_id} path={file.path} alt={file.name}
              class="size-16 rounded-item bg-muted ring-1 ring-border" />
          </button>
        {/each}
        {#if !expanded && images.length > imageLimit}<span>+{images.length - imageLimit}</span>{/if}
      </div>
    {/if}
    {#if summaryFiles.length || (showTopics && item.topics?.length)}
      <div class="mt-1 flex flex-wrap items-center gap-x-3 text-xs text-muted-foreground touch-target:text-13">
        {#each expanded ? summaryFiles : summaryFiles.slice(0,2) as file}<span class="inline-flex min-w-0 max-w-full items-center gap-1"><PaperclipIcon class="shrink-0"/><span class="truncate">{file.name}</span></span>{/each}
        {#if !expanded && summaryFiles.length > 2}<span>+{summaryFiles.length - 2}</span>{/if}
        {#if showTopics}{#each item.topics ?? [] as topic}<BotTopicTag variant="plain" {topic} botId={bot.bot_id} message={item.id}/>{/each}{/if}
      </div>
    {/if}
  </div>
  {#snippet replyButton()}
    <Button variant="ghost" size="xs" class={[primaryActionClass, expandedButtonClass, 'touch-target:@min-[21rem]/actions:@max-[32rem]/actions:ml-1.5']}
      onclick={onreply}>
      <ArrowBendUpLeftIcon class={iconClass}/><span class="truncate">{$t('bots.reply')}</span>
    </Button>
  {/snippet}
  {#snippet moreActions()}
    <Menu.Root>
      <Menu.Trigger>
        {#snippet child({props})}
          <Button {...props} variant="ghost" size="xs" class={!overview ? toolbarIcon : [iconButtonClass, '@min-[32rem]/actions:hidden']} aria-label={$t('bots.moreActions')}>
            {#if !overview}<DotsThreeVerticalIcon class="size-5" weight="bold"/>{:else}<DotsThreeVerticalIcon class="size-4 touch-target:size-[18px]"/>{/if}
          </Button>
        {/snippet}
      </Menu.Trigger>
      <Menu.Content align="end" class="w-max">
        {#each secondaryActions as action}
          <Menu.Item onSelect={action.run}><action.icon/>{action.label}</Menu.Item>
        {/each}
        {#if onremovebookmark && !bot.archived_at}
          {@const remove = onremovebookmark}
          {#if !openTodo}
            <Menu.Item disabled={pending} onSelect={() => change(onstate)}><CircleIcon/>{$t('bots.markTodo')}</Menu.Item>
          {/if}
          <Menu.Item disabled={pending} onSelect={() => change(remove)}><BookmarkSimpleIcon weight="fill"/>{$t('bots.removeBookmark')}</Menu.Item>
        {/if}
      </Menu.Content>
    </Menu.Root>
  {/snippet}
  {#if !overview}
    {#if !expanded}
      <Button variant="ghost" size="xs" class={[actionClass, 'mt-1 ml-auto flex']} aria-controls={id} aria-expanded={false} onclick={toggle}>
        {$t('bots.showMore')}<CaretDownIcon class={iconClass} aria-hidden="true"/>
      </Button>
    {/if}
    {#if footerMounted}
      <div hidden={!expanded} class="sticky bottom-0 mt-1.5 -ml-[34px] flex items-end gap-0.5 border-t bg-muted py-1.5">
        {#if !bot.archived_at}{@render inlineReply?.()}{/if}
        {@render moreActions()}
        <span class="mx-1 mb-2 h-4 w-px bg-border touch-target:mb-3.5"></span>
        <Button variant="ghost" size="xs" class="h-8 px-1 text-muted-foreground touch-target:h-11" aria-controls={id} aria-expanded={true} onclick={toggle}>
          <CaretUpIcon class={iconClass}/>{$t('bots.showLess')}
        </Button>
      </div>
    {/if}
  {:else}
    <div class="@container/actions mt-1.5 -mr-0.5 -ml-1.5 touch-target:mt-0.5 touch-target:-mb-1.5 touch-target:-ml-2">
      <div class="flex items-center gap-0.5" class:flex-wrap={expanded}>
        {#if expanded}
          <Button variant="ghost" size="xs" class={[primaryActionClass, expandedButtonClass]} aria-controls={id} aria-expanded={true} onclick={toggle}>
            <CaretUpIcon class={iconClass}/>{$t('bots.showLess')}
          </Button>
        {/if}
        <Button variant="ghost" size="xs" class={primaryActionClass} aria-label={locate} title={locate} onclick={onjump}>
          <CrosshairSimpleIcon class={iconClass}/>{$t('bots.locateShort')}
        </Button>
        {#each secondaryActions as action}
          <Button variant="ghost" size="xs" class={[actionClass, 'hidden @min-[32rem]/actions:inline-flex']} onclick={action.run}>
            <action.icon class={iconClass}/>{action.label}
          </Button>
        {/each}
        {@render replyButton()}
        {@render moreActions()}
        <Button variant="ghost" size="xs" class={[actionClass, 'mark-action ml-auto']} title={status} disabled={pending} onclick={() => change(onstate)}>
          {#if mark === 'bookmark'}<BookmarkSimpleIcon class={iconClass} weight="fill"/>{:else if done}<CircleIcon class={iconClass}/>{:else}<CheckCircleIcon class={iconClass}/>{/if}{status}
        </Button>
      </div>
    </div>
  {/if}
</article>
{/snippet}

{#if isMobileShell() && !bot.archived_at}
  <div class="swipe-message relative mt-0.5" class:showing={expanded}>
    <MobileSwipeRow width={152} disabled={expanded || pending} onfullswipe={changeMark}>
      {#snippet actions(full)}
        {#if !full}
          <button type="button" class="flex w-[76px] flex-col items-center justify-center gap-1 bg-selected text-xs font-medium" onclick={onjump}>
            <CrosshairSimpleIcon size={18}/>{$t('bots.locateShort')}
          </button>
        {/if}
        <button type="button" class="flex flex-1 flex-col items-center justify-center gap-1 bg-primary-solid text-xs font-medium text-primary-foreground" onclick={changeMark}>
          {#if bookmark}<BookmarkSimpleIcon size={18} weight="fill"/>{:else if done}<CircleIcon size={18}/>{:else}<CheckCircleIcon size={18}/>{/if}
          {done ? $t('bots.reopen') : status}
        </button>
      {/snippet}
      {@render content()}
    </MobileSwipeRow>
  </div>
{:else}
  {@render content()}
{/if}
{#if fileLinkSession && viewerIndex !== undefined}
  <SharedImageViewer sessionId={fileLinkSession.session_id} files={images} bind:open={viewerOpen} bind:index={viewerIndex} />
{/if}

<style>
  .marked-row { --hover: color-mix(in srgb, var(--muted) 50%, transparent); --open: color-mix(in srgb, var(--muted) 80%, transparent); }
  .panel { padding-left: 44px; }
  .panel.expanded { background: var(--muted); }
  .overview { --hover: color-mix(in srgb, var(--muted) 75%, transparent); --open: var(--muted); }
  .swipe-message :global([data-swipe-open]) :global(.mark-action) { visibility: hidden; }
  .swipe-message .marked-row { margin-top: 0; }
  .swipe-message + :global(.swipe-message)::before,
  .marked-row + :global(.marked-row)::before { content: ''; position: absolute; inset: -2px 8px auto; height: 1px; background: color-mix(in srgb, var(--border) 60%, transparent); }
  .expanded, .marked-row:active { background: var(--open); }
  .showing::before, .showing + :global(.swipe-message)::before, .expanded::before, .expanded + :global(.marked-row)::before { opacity: 0; }
  @media (hover: hover) {
    .marked-row:not(.expanded):hover { background: var(--hover); cursor: pointer; }
    .marked-row:hover::before, .marked-row:hover + :global(.marked-row)::before { opacity: 0; }
  }
</style>
