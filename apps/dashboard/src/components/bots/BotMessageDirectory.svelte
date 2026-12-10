<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import { untrack } from 'svelte'
  import { createQueries } from '@tanstack/svelte-query'
  import * as Tabs from '$lib/components/ui/tabs'
  import * as Empty from '$lib/components/ui/empty'
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon'
  import ResolvedTodos from './ResolvedTodos.svelte'
  import ResolvedTodoSection from './ResolvedTodoSection.svelte'
  import BotBookmarks from './BotBookmarks.svelte'
  import BotMessageTabs from './BotMessageTabs.svelte'
  import { botBookmarksQuery, setBotBookmark } from '../../features/bots/botBookmarks'
  import BotAvatar from './BotAvatar.svelte'
  import MobileBotTodoCard from '../../views/mobile/bots/MobileBotTodoCard.svelte'
  import MobileBotContextSheet from '../../views/mobile/bots/MobileBotContextSheet.svelte'
  import MobileBotReplySheet from '../../views/mobile/bots/MobileBotReplySheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { entryQuote, quotedMessage } from '$lib/botQuote'
  import { createQuoteDraft } from '$lib/botQuoteDraft'
  import { toast } from 'svelte-sonner'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { useDeviceRuntime } from '../../device/context'
  import type { createBotDirectory } from '../../features/bots/botDirectory.svelte'
  import { createBotTodos, setBotTodo } from '../../features/bots/botTodos.svelte'
  import type { Bot, BotMessage } from '../../api/types'
  let {directory, mobile = false}: {mobile?: boolean; directory: ReturnType<typeof createBotDirectory>} = $props()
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
  const bookmarks = createQueries(() => ({ queries: bots.map(bot => botBookmarksQuery(device, bot.bot_id)) }), () => device.queryClient)
  const savedCount = $derived(bookmarks.reduce((sum, result) => sum + (result.data?.length ?? 0), 0))

  async function changeBookmark(botId: string, id: string, marked: boolean) {
    try {
      await setBotBookmark(device, botId, id, marked)
      if (!marked) toast.success($t('bots.bookmarkRemoved'), {
        duration: 6000,
        action: { label: $t('common.undo'), onClick: () => void changeBookmark(botId, id, true) },
      })
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error))
    }
  }

  function viewContext(bot: Bot, item: BotMessage) {
    active = { bot, item }
    context = true
  }
</script>

{#snippet card(bot: Bot, item: BotMessage)}
  <MobileBotTodoCard
    {item} botName={bot.name} botId={bot.bot_id}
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
    onignore={() => setBotTodo(device, bot.bot_id, item.id, false)}
  />
{/snippet}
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
    onsubmit={async (text, quote) => {
      const sent = await device.api.sendBotMessage(bot.bot_id, quotedMessage(quote, text))
      if (sent.status === 'failed') throw new Error($t('bots.sendFailed'))
      toast.success($t('bots.replySent'), {
        duration: 6000,
        action: { label: $t('bots.viewReply'), onClick: () => jump(bot, sent.id) },
      })
    }}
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
  {#if directory.error}<ErrorToast message={directory.error.message} retry={directory.retry} />{/if}
  <Tabs.Content value="todo">
    <div class="grid gap-5">
      {#each openGroups as { bot, result } (bot.bot_id)}
        <section class="grid gap-2">
          {@render botHeading(bot)}
          {#if result.error}<ErrorToast message={result.error.message} retry={() => result.refetch()} />{:else if result.isPending}<LoadingRows />{/if}
          {#each result.data?.open ?? [] as item (item.id)}{@render card(bot, item)}{/each}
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
        <ResolvedTodos {groups} showBot onjump={(bot, item) => jump(bot, item.id)} oncontext={viewContext}
          onreopen={(bot, item) => setBotTodo(device, bot.bot_id, item.id, true)} />
      </ResolvedTodoSection>
    {/if}
  </Tabs.Content>
  <Tabs.Content value="bookmarks" class="grid gap-5">
    {#each bots as bot, index (bot.bot_id)}
      {@const result = bookmarks[index]}
      {#if result.error || result.isPending || result.data?.length}
        <section>
          {@render botHeading(bot)}
          {#if result.error}<ErrorToast message={result.error.message} retry={() => result.refetch()} />
          {:else if result.isPending}<LoadingRows />{/if}
          {#if result.data?.length}
            <BotBookmarks {bot} items={result.data} showTopics {mobile} onjump={item => jump(bot, item.id)}
              onremove={id => changeBookmark(bot.bot_id, id, false)} />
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
