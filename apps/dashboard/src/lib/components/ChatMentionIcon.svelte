<script lang="ts">
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { avatarColors } from '../../components/bots/avatar'
  import type { ChatMention } from '$lib/chatMention'
  import HashIcon from 'phosphor-svelte/lib/HashIcon'

  let { mention, picker = false }: { mention: ChatMention; picker?: boolean } = $props()
</script>

<span aria-hidden="true" class={`inline-flex shrink-0 items-center justify-center rounded-full ${picker ? 'size-7 bg-background ring-1 ring-border/70' : 'size-4'}`}>
  {#if mention.kind === 'bot'}
    <BotAvatar shape={mention.shape ?? 'classic'} color={mention.color ?? 'blue'} class={picker ? 'size-5' : 'size-4'} />
  {:else if mention.color}
    <span class={`rounded-full ${picker ? 'size-2.5' : 'size-2'}`} style:background-color={avatarColors[mention.color]}></span>
  {:else}
    <HashIcon class={picker ? 'size-4' : 'size-3.5'} />
  {/if}
</span>
