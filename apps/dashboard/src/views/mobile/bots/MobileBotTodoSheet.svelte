<script lang="ts">
  import { toast } from 'svelte-sonner'
  import { t } from '$lib/i18n'
  import * as Sheet from '$lib/components/ui/sheet'
  import { entryQuote } from '$lib/botQuote'
  import type { BotChatController } from '../../../features/bots/botChat.svelte'
  import type { BotMessage } from '../../../api/types'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import BotMessagesPanel from '../../../components/bots/BotMessagesPanel.svelte'
  import MobileBotSheet from './MobileBotSheet.svelte'
  import MobileBotReplySheet from './MobileBotReplySheet.svelte'
  let {
    chat,
    list = $bindable(),
    open = $bindable(false),
    oncontext,
    onjump,
  }: {
    list: string
    chat: BotChatController
    open: boolean
    oncontext: (id: string) => void
    onjump: (item: BotMessage, bookmark?: boolean) => void
  } = $props()
  const stack = useMobileStack()!
  const bot = $derived(chat.timeline.bot)
  const topicId = $derived(chat.view.topic)
  let reply = $state<BotMessage>()
  let replying = $state(false)
</script>

<MobileBotSheet bind:open class="px-2.5 [&>[data-slot=sheet-close]]:top-[30px]">
  <Sheet.Title class="sr-only">{$t('bots.messagesPanel')}</Sheet.Title>
  {#if bot}
    <BotMessagesPanel fileLinkSession={chat.timeline.fileLinkSession} {bot} {topicId} mobile active={open} bind:list bookmarkOrderTime={chat.bookmarkOrderTime} {onjump} {oncontext} ontodochange={chat.changeTodo} onbookmarkchange={chat.changeBookmark}
      onreply={item => { reply = item; replying = true }}
      onquote={item => stack.back(() => chat.addQuote(entryQuote(item)!))} />
  {/if}
</MobileBotSheet>
{#if replying && reply}<MobileBotReplySheet
    bind:open={replying}
    message={reply}
    onsubmit={async (text, quote) => {
      const sent = await chat.post(text, quote)
      if (sent.status !== 'failed') toast.success($t('bots.replySent'), {
        duration: 6000,
        action: { label: $t('bots.viewReply'), onClick: () => onjump(sent) },
      })
      return sent
    }}
  />{/if}
