<script lang="ts" module>
  export type FileLinkSession = { session_id: string; workspace: string | null } | null
  export type Mark = 'todo' | 'resolved' | 'bookmark'
</script>
<script lang="ts">
  import { tick, type Snippet } from 'svelte'
  import { fade } from 'svelte/transition'
  import { toast } from 'svelte-sonner'
  import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon'
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon'
  import ChatsTeardropIcon from 'phosphor-svelte/lib/ChatsTeardropIcon'
  import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon'
  import CircleIcon from 'phosphor-svelte/lib/CircleIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import CrosshairSimpleIcon from 'phosphor-svelte/lib/CrosshairSimpleIcon'
  import PaperclipIcon from 'phosphor-svelte/lib/PaperclipIcon'
  import QuotesIcon from 'phosphor-svelte/lib/QuotesIcon'
  import { MessageResponse } from '$lib/components/ai-elements/message'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { Button } from '$lib/components/ui/button'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import { attachedPaths, attachedFile, splitAttachments } from '$lib/attachmentBlocks'
  import { messageText, parseUserInput, todoSummary, quoteText } from '$lib/botQuote'
  import { copyText } from '$lib/copyText'
  import { currentLocale, t } from '$lib/i18n'
  import type { Bot, BotMessage } from '../../api/types'
  import CoworkRequestCard from './CoworkRequestCard.svelte'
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
  const linkBase = $derived(fileLinkSession?.workspace ? fileLinkSession.workspace.replace(/\/+$/, '') + '/' : null)
  const done = $derived(mark === 'resolved' && item.todo?.state === 'done' ? item.todo : null)
  const status = $derived($t(mark === 'bookmark' ? 'bots.removeBookmark' : done ? 'bots.reopen' : 'bots.cancelTodo'))
  const locate = $derived($t('bots.locateInChat', {name: author, time: new Date(item.created_at).toLocaleString($currentLocale)}))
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
<article bind:this={row} out:fade={{duration:180}} class="marked-row group relative mt-0.5 grid grid-cols-[minmax(0,1fr)_auto] items-start gap-x-2 rounded-item py-2.5 pr-2 pl-2.5 touch-target:pr-1.5 touch-target:pb-3 touch-target:pl-3"
  class:expanded class:overview
  onclick={event => { if (!expanded && event.target instanceof Element && !event.target.closest('button,a')) void toggle() }}>
  <button bind:this={header} type="button" aria-expanded={expanded} aria-controls={id} onclick={toggle}
    class="col-start-1 col-end-3 row-start-1 grid min-w-0 grid-cols-subgrid text-left select-text">
    <span class="flex min-h-6 min-w-0 items-center gap-1 text-xs text-muted-foreground touch-target:min-h-11 touch-target:text-13">
      {#if !user}<BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-4"/>{/if}
      <span class="font-medium text-foreground">{author}</span> · <MessageTime value={item.created_at} class="px-0"/>
      {#if done}<span class="truncate">· {done.by === 'user' ? $t('bots.resolvedByYou') : $t('bots.closedByBot',{name:bot.name})} <time datetime={done.at}>{new Date(done.at).toLocaleTimeString($currentLocale,{hour:'2-digit',minute:'2-digit'})}</time></span>{/if}
      {#if mark === 'bookmark' && item.todo?.state === 'open'}<span class="inline-flex items-center gap-1 text-primary"><CircleIcon size={12}/>{$t('bots.todos')}</span>
      {:else if mark !== 'bookmark' && item.bookmarked_at}<BookmarkSimpleIcon size={12} weight="fill" aria-label={$t('bots.bookmarks')}/>{/if}
    </span>
    {#if !expanded}<span class="col-span-2 line-clamp-3 text-13 leading-5 [overflow-wrap:anywhere] touch-target:text-15 touch-target:leading-[22px]">{todoSummary(item)}</span>{/if}
  </button>
  <div class="col-start-2 row-start-1 flex items-center gap-0.5">
    <!-- The outline is drawn inside so touch layouts keep a 44px hit area around a compact button. -->
    <Button variant="ghost" size="xs" class="group/state h-auto p-0 text-muted-foreground hover:bg-transparent touch-target:min-h-11" disabled={pending} onclick={change}>
      <span class="inline-flex h-6 items-center gap-1 rounded-action border border-border px-2 transition-colors group-hover/state:bg-muted group-hover/state:text-foreground touch-target:h-8 touch-target:px-2.5 touch-target:text-13 touch-target:[&_svg]:size-3.5">
        {#if mark === 'bookmark'}<BookmarkSimpleIcon weight="fill"/>{:else if done}<CircleIcon/>{:else}<CheckCircleIcon/>{/if}{status}
      </span>
    </Button>
    <Tooltip.Provider>
      <Tooltip.Root>
        <Tooltip.Trigger>
          {#snippet child({ props })}
            <Button {...props} variant="ghost" size="icon-circle-xs" class="text-muted-foreground group-hover:text-heading touch-target:size-11" aria-label={locate} onclick={onjump}><CrosshairSimpleIcon class="size-[15px] touch-target:size-[18px]"/></Button>
          {/snippet}
        </Tooltip.Trigger>
        <Tooltip.Content>{locate}</Tooltip.Content>
      </Tooltip.Root>
    </Tooltip.Provider>
  </div>
  <div id={id} class="col-span-2 min-w-0 text-13 leading-5 [overflow-wrap:anywhere] touch-target:text-15 touch-target:leading-[22px]">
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
          <p class="whitespace-pre-wrap">{user.text}</p>
        {/if}
      {:else}
        {#each splitAttachments(item.content) as part}
          {#if part.kind === 'text'}
            <MessageResponse content={part.text} markdown={part.markdown ?? true} variant="context" sessionId={fileLinkSession?.session_id} {linkBase} />
          {/if}
        {/each}
      {/if}
    {/if}
    {#if files.length || (showTopics && item.topics?.length)}
      <div class="mt-1 flex flex-wrap items-center gap-x-3 text-xs text-muted-foreground touch-target:text-13">
        {#each expanded ? files : files.slice(0,2) as file}<span class="inline-flex min-w-0 max-w-full items-center gap-1"><PaperclipIcon class="shrink-0"/><span class="truncate">{file.name}</span></span>{/each}
        {#if !expanded && files.length > 2}<span>+{files.length - 2}</span>{/if}
        {#if showTopics}{#each item.topics ?? [] as topic}<BotTopicTag plain {topic} botId={bot.bot_id} message={item.id}/>{/each}{/if}
      </div>
    {/if}
  </div>
  {#if expanded}
    <div class="col-span-2 mt-1.5 flex flex-wrap items-center text-muted-foreground touch-target:grid touch-target:grid-cols-5 [&>button]:gap-1 [&>button]:px-1.5 touch-target:[&>button]:h-11 touch-target:[&>button]:px-0">
      <Button id="{id}-reply" aria-expanded={replyBox ? replyTriggerId === id + '-reply' : undefined} aria-controls={replyBox ? id + '-form' : undefined} variant="ghost" size="xs" class="text-primary" onclick={() => onreply(id + '-reply')}><ArrowBendUpLeftIcon/>{$t('bots.reply')}</Button>
      <Button variant="ghost" size="xs" onclick={onquote}><QuotesIcon/>{$t('bots.quote')}</Button>
      <Button variant="ghost" size="xs" onclick={copy}><CopyIcon/>{$t('common.copy')}</Button>
      <Button variant="ghost" size="xs" onclick={oncontext}><ChatsTeardropIcon/>{$t('bots.context')}</Button>
      <Button variant="ghost" size="xs" class="ml-auto touch-target:w-full" aria-label={$t('bots.showLess')} onclick={toggle}><CaretUpIcon/><span class="touch-target:hidden">{$t('bots.showLess')}</span></Button>
    </div>
    {#if replyBox && replyTriggerId === id + '-reply'}<div id="{id}-form" class="col-span-2">{@render replyBox(item)}</div>{/if}
  {/if}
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
