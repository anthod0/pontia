<script lang="ts" module>
  export type FileLinkSession = { session_id: string; workspace: string | null } | null
  export type Mark = 'todo' | 'resolved' | 'bookmark'
</script>
<script lang="ts">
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
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import { attachedPaths, attachedFile, splitAttachments } from '$lib/attachmentBlocks'
  import { messageText, parseUserInput, todoSummary, quoteText } from '$lib/botQuote'
  import { copyText } from '$lib/copyText'
  import { currentLocale, t } from '$lib/i18n'
  import type { Bot, BotMessage } from '../../api/types'
  import CoworkRequestCard from './CoworkRequestCard.svelte'
  import UploadedFiles from '../chat/files/UploadedFiles.svelte'
  import SentSecrets from '../chat/SentSecrets.svelte'
  import BotAvatar from './BotAvatar.svelte'
  import BotTopicTag from './BotTopicTag.svelte'

  let { bot, item, mark, showTopics = true, overview = false, fileLinkSession, onstate, onjump, onreply, onquote, oncontext, replyBox, replyTriggerId }: {
    bot: Bot
    item: BotMessage
    mark: Mark
    showTopics?: boolean
    overview?: boolean
    fileLinkSession?: FileLinkSession
    onstate: () => void | Promise<void>
    onjump: () => void
    onreply: (triggerId: string) => void
    onquote: () => void
    oncontext: () => void
    replyBox?: Snippet<[BotMessage]>
    replyTriggerId?: string
  } = $props()
  const id = $props.id()
  let expanded = $state(false)
  let pending = $state(false)
  let row: HTMLElement
  let header: HTMLButtonElement
  const user = $derived(item.kind === 'user_input' ? parseUserInput(item.content) : null)
  const author = $derived(user ? $t('bots.you') : bot.name)
  const files = $derived(user?.files ?? attachedPaths(item.content).map(attachedFile))
  const showUploads = $derived(expanded && user?.files.length && fileLinkSession)
  const summaryFiles = $derived(showUploads ? [] : files)
  const linkBase = $derived(fileLinkSession?.workspace ? fileLinkSession.workspace.replace(/\/+$/, '') + '/' : null)
  const done = $derived(mark === 'resolved' && item.todo?.state === 'done' ? item.todo : null)
  const status = $derived($t(mark === 'bookmark' ? 'bots.removeBookmark' : done ? 'bots.reopen' : 'bots.cancelTodo'))
  const locate = $derived($t('bots.locateInChat', {name: author, time: new Date(item.created_at).toLocaleString($currentLocale)}))
  const expandedButtonClass = 'aria-expanded:not-hover:bg-transparent aria-expanded:not-hover:text-muted-foreground'
  const toggleLabel = $derived($t(expanded ? 'bots.showLess' : 'bots.showMore'))
  const actionClass = 'min-w-0 shrink px-1.5 text-muted-foreground touch-target:h-11 touch-target:px-2 touch-target:text-13'
  const iconClass = 'size-3.5 touch-target:size-4'
  const iconButtonClass = 'size-6 p-0 text-muted-foreground touch-target:size-11'
  const actions = $derived([
    { label: $t('bots.locate'), description: locate, icon: CrosshairSimpleIcon, run: onjump, visibility: '@max-[17rem]/actions:hidden touch-target:@max-[21.5rem]/actions:hidden' },
    { label: $t('bots.context'), icon: ChatsTeardropIcon, run: oncontext, visibility: '@max-[22rem]/actions:hidden touch-target:@max-[27rem]/actions:hidden' },
    { label: $t('bots.quote'), icon: QuotesIcon, run: onquote, visibility: '@max-[26rem]/actions:hidden touch-target:@max-[31.5rem]/actions:hidden' },
    { label: $t('common.copy'), icon: CopyIcon, run: copy, visibility: '@max-[28rem]/actions:hidden touch-target:@max-[33rem]/actions:hidden' },
  ])
  let hiddenActions = $state<typeof actions>([])

  function menuChanged(open: boolean) {
    if (!open) return
    const buttons = row.querySelectorAll('[data-overflow-action]')
    hiddenActions = actions.filter((_, i) => getComputedStyle(buttons[i]).display === 'none')
  }

  async function change() {
    if (pending) return
    pending = true
    try {
      await onstate()
    } finally {
      pending = false
    }
  }

  async function toggle() {
    if (!expanded && document.getSelection()?.toString()) return
    expanded = !expanded
    if (!expanded) {
      const scroller = row.parentElement?.closest('.overflow-auto, .overflow-y-auto')
      const above = row.getBoundingClientRect().top < (scroller?.getBoundingClientRect().top ?? 0)
      await tick()
      header.focus({ preventScroll: true })
      if (above) row.scrollIntoView({ block: 'start', behavior: 'smooth' })
    }
  }

  async function copy() {
    if (await copyText(messageText(item))) toast.success($t('common.copied'), { duration: 1500 })
    else toast.error($t('files.copyFailed'), { duration: 6000 })
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<article bind:this={row} out:fade={{duration:180}} class="marked-row relative mt-0.5 rounded-item py-2.5 pr-2 pl-2.5 touch-target:pr-1.5 touch-target:pb-3 touch-target:pl-3"
  class:expanded class:overview
  onclick={event => { if (!expanded && event.target instanceof Element && !event.target.closest('button,a,[data-reply-form]')) void toggle() }}>
  <button bind:this={header} type="button" aria-expanded={expanded} aria-controls={id} onclick={toggle}
    class="block w-full min-w-0 text-left select-text">
    <span class="flex min-h-6 min-w-0 items-center gap-1 text-xs text-muted-foreground touch-target:text-13">
      {#if !user}<BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-4"/>{/if}
      <span class="font-medium text-foreground">{author}</span> · <MessageTime value={item.created_at} class="px-0"/>
      {#if done}<span class="truncate">· {done.by === 'user' ? $t('bots.resolvedByYou') : $t('bots.closedByBot',{name:bot.name})} <time datetime={done.at}>{new Date(done.at).toLocaleTimeString($currentLocale,{hour:'2-digit',minute:'2-digit'})}</time></span>{/if}
      {#if mark === 'bookmark' && item.todo?.state === 'open'}<span class="inline-flex items-center gap-1 text-primary"><CircleIcon size={12}/>{$t('bots.todos')}</span>
      {:else if mark !== 'bookmark' && item.bookmarked_at}<BookmarkSimpleIcon size={12} weight="fill" aria-label={$t('bots.bookmarks')}/>{/if}
    </span>
    {#if !expanded}<span class="line-clamp-3 text-13 leading-5 [overflow-wrap:anywhere] touch-target:text-15 touch-target:leading-[22px]">{todoSummary(item)}</span>{/if}
  </button>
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
            <MessageResponse content={part.text} markdown={part.markdown ?? true} variant="context" sessionId={fileLinkSession?.session_id} {linkBase} />
          {/if}
        {/each}
      {/if}
    {/if}
    {#if showUploads && user}
      <UploadedFiles files={user.files} sessionId={fileLinkSession?.session_id} class="mt-1 ml-0" />
    {/if}
    {#if summaryFiles.length || (showTopics && item.topics?.length)}
      <div class="mt-1 flex flex-wrap items-center gap-x-3 text-xs text-muted-foreground touch-target:text-13">
        {#each expanded ? summaryFiles : summaryFiles.slice(0,2) as file}<span class="inline-flex min-w-0 max-w-full items-center gap-1"><PaperclipIcon class="shrink-0"/><span class="truncate">{file.name}</span></span>{/each}
        {#if !expanded && files.length > 2}<span>+{files.length - 2}</span>{/if}
        {#if showTopics}{#each item.topics ?? [] as topic}<BotTopicTag variant="plain" {topic} botId={bot.bot_id} message={item.id}/>{/each}{/if}
      </div>
    {/if}
  </div>
  <div class="@container/actions mt-1.5 -mr-0.5 -ml-1.5 touch-target:mt-0.5 touch-target:-mb-1.5 touch-target:-ml-2">
    <div class="flex items-center gap-0.5">
      <Button variant="ghost" size="xs" class={actionClass} title={status} disabled={pending} onclick={change}>
        {#if mark === 'bookmark'}<BookmarkSimpleIcon class={iconClass} weight="fill"/>{:else if done}<CircleIcon class={iconClass}/>{:else}<CheckCircleIcon class={iconClass}/>{/if}<span class="truncate">{status}</span>
      </Button>
      <Button id="{id}-reply" aria-expanded={replyBox ? replyTriggerId === id + '-reply' : undefined} aria-controls={replyBox ? id + '-form' : undefined} variant="ghost" size="xs" class={[actionClass, expandedButtonClass]} onclick={() => onreply(id + '-reply')}><ArrowBendUpLeftIcon class={iconClass}/><span class="truncate">{$t('bots.reply')}</span></Button>
      {#each actions as action}
        <Button data-overflow-action variant="ghost" size="xs" class={[actionClass, action.visibility]}
          aria-label={action.description} title={action.description ?? action.label} onclick={action.run}>
          <action.icon class={iconClass}/><span class="truncate">{action.label}</span>
        </Button>
      {/each}
      <Menu.Root onOpenChange={menuChanged}>
        <Menu.Trigger>
          {#snippet child({props})}
            <Button {...props} variant="ghost" size="xs" class={[iconButtonClass, 'hidden @max-[28rem]/actions:inline-flex touch-target:@max-[33rem]/actions:inline-flex']} aria-label={$t('bots.moreActions')}>
              <DotsThreeVerticalIcon class="size-4 touch-target:size-[18px]"/>
            </Button>
          {/snippet}
        </Menu.Trigger>
        <Menu.Content align="end" class="w-max">
          {#each hiddenActions as action}
            <Menu.Item onSelect={action.run} aria-label={action.description}><action.icon/>{action.label}</Menu.Item>
          {/each}
        </Menu.Content>
      </Menu.Root>
      <Button variant="ghost" size="xs" class={[iconButtonClass, expandedButtonClass, 'ml-auto']} aria-label={toggleLabel} title={toggleLabel}
        aria-controls={id} aria-expanded={expanded} onclick={toggle}>
        {#if expanded}<CaretUpIcon class={iconClass}/>{:else}<CaretDownIcon class={iconClass}/>{/if}
      </Button>
    </div>
  </div>
  {#if replyBox && replyTriggerId === id + '-reply'}<div id="{id}-form" data-reply-form>{@render replyBox(item)}</div>{/if}
</article>

<style>
  .marked-row { --hover: color-mix(in srgb, var(--muted) 50%, transparent); --open: color-mix(in srgb, var(--muted) 80%, transparent); }
  .overview { --hover: color-mix(in srgb, var(--muted) 75%, transparent); --open: var(--muted); }
  .marked-row + :global(.marked-row)::before { content: ''; position: absolute; inset: -2px 8px auto; height: 1px; background: color-mix(in srgb, var(--border) 60%, transparent); }
  .expanded, .marked-row:active { background: var(--open); }
  .expanded::before, .expanded + :global(.marked-row)::before { opacity: 0; }
  @media (hover: hover) {
    .marked-row:not(.expanded):hover { background: var(--hover); cursor: pointer; }
    .marked-row:hover::before, .marked-row:hover + :global(.marked-row)::before { opacity: 0; }
  }
</style>
