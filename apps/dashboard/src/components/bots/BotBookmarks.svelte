<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import PaperclipIcon from 'phosphor-svelte/lib/PaperclipIcon'
  import * as Empty from '$lib/components/ui/empty'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { attachedPaths, attachedFile } from '$lib/attachmentBlocks'
  import { parseUserInput, todoSummary } from '$lib/botQuote'
  import { t } from '$lib/i18n'
  import type { Bot, BotMessage } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import BotAvatar from './BotAvatar.svelte'
  import BotTopicTag from './BotTopicTag.svelte'
  import BotTodoScope from './BotTodoScope.svelte'

  let {bot, topicId, mobile = false, onjump, onchange}: {
    bot: Bot
    topicId: string | null
    mobile?: boolean
    onjump: (message: BotMessage) => void
    onchange: (id: string, marked: boolean, undo: boolean) => Promise<void>
  } = $props()
  const device = useDeviceRuntime()
  let scope = $derived(topicId)
  const bookmarks = createQuery(() => ({
    queryKey: ['bot-bookmarks', bot.bot_id],
    queryFn: ({signal}) => device.api.getBotBookmarks(bot.bot_id, signal),
  }), () => device.queryClient)
  let removing = $state<string[]>([])
  const items = $derived(bookmarks.data?.filter(item =>
    !removing.includes(item.id) && (!scope || item.topics?.some(topic => topic.id === scope))
  ))

  async function remove(id: string) {
    removing.push(id)
    try { await onchange(id, false, true) }
    finally { removing = removing.filter(item => item !== id) }
  }
</script>

{#if topicId}<BotTodoScope {topicId} onPopover={mobile} bind:scope />{/if}
{#if bookmarks.error}
  <p role="alert">{bookmarks.error.message} <button onclick={() => bookmarks.refetch()}>{$t('common.retry')}</button></p>
{:else if !items}
  <p role="status" class="p-3 text-sm text-muted-foreground">{$t('common.loading')}</p>
{:else if items.length}
  <ul class="divide-y">
    {#each items as item (item.id)}
      {@const files = item.kind === 'user_input' ? parseUserInput(item.content).files : attachedPaths(item.content).map(attachedFile)}
      <li class="flex items-start gap-2 py-3">
        <div class="min-w-0 flex-1">
          <button class="block w-full text-left" onclick={() => onjump(item)}>
            <span class="flex items-center gap-1.5 text-xs text-muted-foreground">
              {#if item.kind === 'user_input'}{$t('bots.you')}{:else}<BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-4" />{bot.name}{/if}
              · <MessageTime value={item.created_at} />
            </span>
            <span class="mt-1 line-clamp-2 text-sm [overflow-wrap:anywhere]">{todoSummary(item)}</span>
            {#each files as file}<span class="mt-1 flex items-center gap-1 text-xs text-muted-foreground"><PaperclipIcon /><span class="truncate">{file.name}</span></span>{/each}
          </button>
          {#each item.topics ?? [] as topic}<BotTopicTag {topic} botId={bot.bot_id} message={item.id} />{/each}
        </div>
        <button class={['grid shrink-0 place-items-center rounded-item text-muted-foreground hover:bg-muted', mobile ? 'size-11' : 'size-7']} aria-label={$t('bots.removeBookmark')} title={$t('bots.removeBookmark')} onclick={() => remove(item.id)}>
          <BookmarkSimpleIcon weight="fill" class="size-4" />
        </button>
      </li>
    {/each}
  </ul>
{:else}
  <Empty.Root class="min-h-0 p-6"><Empty.Header>
    <Empty.Media variant="icon"><BookmarkSimpleIcon /></Empty.Media>
    <Empty.Title>{$t('bots.noBookmarks')}</Empty.Title>
    <Empty.Description>{$t('bots.bookmarkHint')}</Empty.Description>
  </Empty.Header></Empty.Root>
{/if}
