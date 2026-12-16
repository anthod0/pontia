<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import { untrack } from 'svelte'
  import { createQueries } from '@tanstack/svelte-query'
  import * as Dialog from '$lib/components/ui/dialog'
  import FilePreviewPanel from '../chat/FilePreviewPanel.svelte'
  import { provideFilePreviewNavigator, type FilePreviewTarget } from '../chat/filePreviewContext'
  import * as Tabs from '$lib/components/ui/tabs'
  import * as Empty from '$lib/components/ui/empty'
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon'
  import ResolvedTodos from './ResolvedTodos.svelte'
  import ResolvedTodoSection from './ResolvedTodoSection.svelte'
  import MarkedMessage, { type Mark } from './MarkedMessage.svelte'
  import BotMessageTabs from './BotMessageTabs.svelte'
  import { botBookmarksQuery, createBookmarkActions } from '../../features/bots/botBookmarks'
  import BotAvatar from './BotAvatar.svelte'
  import MobileBotContextSheet from '../../views/mobile/bots/MobileBotContextSheet.svelte'
  import MobileBotReplySheet from '../../views/mobile/bots/MobileBotReplySheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { entryQuote, quotedMessage } from '$lib/botQuote'
  import { createQuoteDraft } from '$lib/botQuoteDraft'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { useDeviceRuntime } from '../../device/context'
  import type { createBotDirectory } from '../../features/bots/botDirectory.svelte'
  import { createBotTodos, setBotTodo } from '../../features/bots/botTodos.svelte'
  import type { Bot, BotMessage } from '../../api/types'
  let {directory}: {directory: ReturnType<typeof createBotDirectory>} = $props()
  const device = useDeviceRuntime()
  const stack = useMobileStack()
  const todos = createBotTodos(device, untrack(() => directory))
  let active = $state<{ bot: Bot; item: BotMessage }>()
  let context = $state(false),
    reply = $state(false)
  function jump(bot: Bot, id: string) {
    const go = () => navigate('/bots/' + encodeURIComponent(bot.bot_id), { message: id })
    if (stack?.layers.length) stack.back(go)
    else void go()
  }
  const openGroups = $derived(todos.groups.filter(({result}) => !result.data || result.data.open.length))
  const count = $derived(todos.groups.reduce((sum, {result}) => sum + (result.data?.open.length ?? 0), 0))
  const groups = $derived(todos.groups.map(({ bot, result }) => ({ bot, items: result.data?.recently_resolved ?? [] })))
  const resolved = $derived(groups.reduce((sum, group) => sum + group.items.length, 0))
  const bots = $derived(directory.bots ?? [])
  const sessions = $derived(new Map(bots.map((bot, index) => [bot.bot_id, directory.summaries[index]?.file_link_session])))
  let preview = $state.raw<FilePreviewTarget>()
  provideFilePreviewNavigator({ open: target => { preview = target } })
  const bookmarks = createQueries(() => ({ queries: bots.map(bot => botBookmarksQuery(device, bot.bot_id)) }), () => device.queryClient)
  const savedCount = $derived(bookmarks.reduce((sum, result) => sum + (result.data?.length ?? 0), 0))

  const bookmarkActions = createBookmarkActions(device)
  function sortedBookmarks(botId: string, items: BotMessage[]) {
    return items.toSorted((a, b) => bookmarkActions.orderTime(botId, b).localeCompare(bookmarkActions.orderTime(botId, a)) || b.id.localeCompare(a.id))
  }

  function viewContext(bot: Bot, item: BotMessage) {
    active = { bot, item }
    context = true
  }
</script>

{#snippet messageRow(bot: Bot, item: BotMessage, mark: Mark)}
  <MarkedMessage
    {item} {bot} {mark} overview fileLinkSession={sessions.get(bot.bot_id)}
    onjump={() => jump(bot, item.id)}
    oncontext={() => viewContext(bot, item)}
    onreply={() => {
      active = { bot, item }
      reply = true
    }}
    onquote={() => {
      createQuoteDraft(device.id, bot.bot_id).current = entryQuote(item)
      void navigate('/bots/' + encodeURIComponent(bot.bot_id))
    }}
    onstate={() => mark === 'bookmark' ? bookmarkActions.change(bot.bot_id, item.id, false, true) : setBotTodo(device, bot.bot_id, item.id, mark === 'resolved')}
  />
{/snippet}
<Dialog.Root open={!!preview} onOpenChange={open => { if (!open) preview = undefined }}>
  <Dialog.Content showCloseButton={false} class="flex h-[80dvh] flex-col gap-0 overflow-hidden p-0 sm:max-w-3xl">
    <Dialog.Title class="sr-only">{$t('files.preview')}</Dialog.Title>
    {#if preview}<FilePreviewPanel target={preview} onclose={() => { preview = undefined }} />{/if}
  </Dialog.Content>
</Dialog.Root>
{#if active && context}<MobileBotContextSheet
    bind:open={context}
    bot={active.bot}
    id={active.item.id}
    onjump={(id) => jump(active!.bot, id)}
  />{/if}
{#if active && reply}
  {@const bot = active.bot}
  <MobileBotReplySheet
    bind:open={reply}
    message={active.item}
    onsubmit={(text, quote) => device.api.sendBotMessage(bot.bot_id, quotedMessage(quote, text))}
  />
{/if}
{#snippet botHeading(bot: Bot)}
  <h2>
    <button
      class="flex min-h-11 items-center gap-2 font-semibold"
      onclick={() => navigate('/bots/' + encodeURIComponent(bot.bot_id))}
    >
      <BotAvatar class="size-7" shape={bot.avatar_shape} color={bot.avatar_color} />{bot.name}
    </button>
  </h2>
{/snippet}

<Tabs.Root value="todo" class="min-w-0 gap-3">
  <BotMessageTabs todos={count} bookmarks={savedCount} />
  {#if directory.error}<ErrorToast message={directory.error} retry={directory.retry} />{/if}
  <Tabs.Content value="todo">
    <div class="grid gap-5">
      {#each openGroups as { bot, result } (bot.bot_id)}
        <section>
          {@render botHeading(bot)}
          {#if result.error}<ErrorToast message={result.error} retry={() => result.refetch()} />{:else if result.isPending}<LoadingRows />{/if}
          {#each result.data?.open ?? [] as item (item.id)}{@render messageRow(bot, item, 'todo')}{/each}
        </section>
      {:else}
        {#if directory.pending}<LoadingRows />
        {:else if !directory.error}<Empty.Root><Empty.Header>
          <Empty.Media variant="icon"><CheckCircleIcon /></Empty.Media>
          <Empty.Title>{$t('bots.noTodos')}</Empty.Title>
        </Empty.Header></Empty.Root>{/if}
      {/each}
    </div>
    {#if resolved}
      <ResolvedTodoSection count={resolved}>
        <ResolvedTodos {groups}>
          {#snippet row(bot, item)}{@render messageRow(bot, item, 'resolved')}{/snippet}
        </ResolvedTodos>
      </ResolvedTodoSection>
    {/if}
  </Tabs.Content>
  <Tabs.Content value="bookmarks" class="grid gap-5">
    {#each bots as bot, index (bot.bot_id)}
      {@const result = bookmarks[index]}
      {#if result.error || result.isPending || result.data?.length}
        <section>
          {@render botHeading(bot)}
          {#if result.error}<ErrorToast message={result.error} retry={() => result.refetch()} />
          {:else if result.isPending}<LoadingRows />{/if}
          {#if result.data?.length}
            {#each sortedBookmarks(bot.bot_id, result.data) as item (item.id)}{@render messageRow(bot, item, 'bookmark')}{/each}
          {/if}
        </section>
      {/if}
    {/each}
    {#if !bots.length && directory.pending}<LoadingRows />
    {:else if !savedCount && !directory.error && !directory.pending && bookmarks.every(result => result.isSuccess)}
      <Empty.Root><Empty.Header>
        <Empty.Media variant="icon"><BookmarkSimpleIcon /></Empty.Media>
        <Empty.Title>{$t('bots.noBookmarks')}</Empty.Title>
        <Empty.Description>{$t('bots.bookmarkHint')}</Empty.Description>
      </Empty.Header></Empty.Root>
    {/if}
  </Tabs.Content>
</Tabs.Root>
