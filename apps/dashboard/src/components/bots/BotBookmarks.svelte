<script lang="ts">
  import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon'
  import PaperclipIcon from 'phosphor-svelte/lib/PaperclipIcon'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { attachedPaths, attachedFile } from '$lib/attachmentBlocks'
  import { parseUserInput, todoSummary } from '$lib/botQuote'
  import { t } from '$lib/i18n'
  import type { Bot, BotMessage } from '../../api/types'
  import BotAvatar from './BotAvatar.svelte'
  import BotTopicTag from './BotTopicTag.svelte'

  let { bot, items, showTopics, mobile, onjump, onremove }: {
    bot: Bot
    items: BotMessage[]
    showTopics: boolean
    mobile: boolean
    onjump: (message: BotMessage) => void
    onremove: (id: string) => void
  } = $props()
</script>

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
        {#if showTopics}{#each item.topics ?? [] as topic}<BotTopicTag {topic} botId={bot.bot_id} message={item.id} />{/each}{/if}
      </div>
      <button class={['grid shrink-0 place-items-center rounded-item text-muted-foreground hover:bg-muted', mobile ? 'size-11' : 'size-7']} aria-label={$t('bots.removeBookmark')} title={$t('bots.removeBookmark')} onclick={() => onremove(item.id)}>
        <BookmarkSimpleIcon weight="fill" class="size-4" />
      </button>
    </li>
  {/each}
</ul>
