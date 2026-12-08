<script lang="ts">
  import { t } from '$lib/i18n'
  import * as Sheet from '$lib/components/ui/sheet'
  import { entryQuote } from '$lib/botQuote'
  import type { BotChatController } from '../../../features/bots/botChat.svelte'
  import type { BotMessage } from '../../../api/types'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import BotMessagesPanel from '../../../components/bots/BotMessagesPanel.svelte'
  import MobileBotSheet from './MobileBotSheet.svelte'
  import MobileBotTodoRow from './MobileBotTodoRow.svelte'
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
  let scope = $derived(open ? topicId : null)
  let reply = $state<BotMessage>()
  let replying = $state(false)
</script>

<MobileBotSheet bind:open class="[&>[data-slot=sheet-close]]:top-[30px]">
  <Sheet.Title class="sr-only">{$t('bots.messagesPanel')}</Sheet.Title>
  {#if bot}
    <BotMessagesPanel {bot} {topicId} topicTitle={chat.detail.topic?.title} mobile active={open} bind:scope bind:list bookmarkOrderTime={chat.bookmarkOrderTime} {onjump} {oncontext} onreopen={id => chat.changeTodo(id, true)} onbookmarkchange={chat.changeBookmark}>
      {#snippet pending(items, showTopics)}
        <ul class="divide-y divide-border rounded-item border bg-card px-2">
          {#each items as item (item.id)}
            <MobileBotTodoRow
              {item} {bot} {showTopics}
              onjump={() => onjump(item)}
              oncontext={() => oncontext(item.id)}
              onreply={() => {
                reply = item
                replying = true
              }}
              onquote={() => stack.back(() => chat.addQuote(entryQuote(item)!))}
              onignore={() => chat.changeTodo(item.id, false)}
            />
          {/each}
        </ul>
      {/snippet}
    </BotMessagesPanel>
  {/if}
</MobileBotSheet>
{#if replying && reply}<MobileBotReplySheet
    bind:open={replying}
    message={reply}
    onsubmit={chat.post}
  />{/if}
