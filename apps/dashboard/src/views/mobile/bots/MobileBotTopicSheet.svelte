<script lang="ts">
  import * as Sheet from '$lib/components/ui/sheet'
  import MobileBotSheet from './MobileBotSheet.svelte'
  import BotNewTopicButton from '../../../components/bots/BotNewTopicButton.svelte'
  import MobileBotTopicList from './MobileBotTopicList.svelte'
  import { t } from '$lib/i18n'
  import BotAvatar from '../../../components/bots/BotAvatar.svelte'
  import type { ComponentProps } from 'svelte'
  import type { Bot, BotEntry, BotTopicFilter } from '../../../api/types'

  let { open = $bindable(), bot, chat, latest, filter = 'open', onselect }: {
    open: boolean
    bot: Bot
    chat: ComponentProps<typeof MobileBotTopicList>['chat']
    latest?: BotEntry
    filter?: BotTopicFilter
    onselect: (id?: string) => void
  } = $props()
</script>

<MobileBotSheet bind:open height="85dvh">
  {#snippet header()}
    <BotAvatar class="size-5 shrink-0" shape={bot.avatar_shape} color={bot.avatar_color} />
    <Sheet.Title class="min-w-0 flex-1 truncate text-lg font-semibold">{$t('botTopics.namedTopics', { name: bot.name })}</Sheet.Title>
    {#if !bot.archived_at}<BotNewTopicButton mobile botId={bot.bot_id} onopen={onselect}/>{/if}
  {/snippet}
  <MobileBotTopicList readonly={!!bot.archived_at} {chat} {latest} initialFilter={filter} onselect={onselect}/>
</MobileBotSheet>
