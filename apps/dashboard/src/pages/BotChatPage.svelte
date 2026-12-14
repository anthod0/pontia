<script lang="ts">
  import { chatMentionContext } from '$lib/chatMention'
  import { setContext, untrack } from 'svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { createBotChat } from '../features/bots/botChat.svelte'
  import BotRenameTopicDialog from '../components/bots/BotRenameTopicDialog.svelte'
  import MobileBotChat from '../views/mobile/bots/MobileBotChat.svelte'
  import DesktopBotChat from '../views/desktop/bots/DesktopBotChat.svelte'
  let { botId }: { botId: string } = $props()
  const chat = createBotChat(untrack(() => botId))
  setContext(chatMentionContext, () => chat.mentions)
</script>

{#if isMobileShell()}<MobileBotChat {chat} />{:else}<DesktopBotChat {chat} />{/if}
{#if chat.renaming}<BotRenameTopicDialog {chat} topic={chat.renaming}/>{/if}
