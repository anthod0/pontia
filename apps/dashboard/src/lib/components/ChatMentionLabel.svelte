<script lang="ts">
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import type { ChatMention } from '$lib/chatMention'

  let { mention, picker = false }: { mention: ChatMention; picker?: boolean } = $props()
  const label = $derived(mention.kind === 'bot'
    ? mention.name
    : `${mention.bot ? mention.bot.name + ' ' : ''}#${mention.name}`)
</script>

{#if mention.bot || mention.kind === 'bot'}
  <BotAvatar shape={mention.bot?.avatar_shape ?? 'classic'} color={mention.bot?.avatar_color ?? 'blue'} class={picker ? 'size-5 shrink-0' : 'size-4 shrink-0'} />
{/if}<span class={picker ? 'truncate' : 'min-w-0 [overflow-wrap:anywhere]'}>{label}</span>
