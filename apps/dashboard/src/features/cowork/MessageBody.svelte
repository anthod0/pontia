<script lang="ts">
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import type { Members, ChannelMessage } from './types'

  let { message, bots }: { message: ChannelMessage; bots: Members['bots'] } = $props()
  const parts = $derived.by(() => {
    const names = bots
      .filter((bot) => message.mentions.some((m) => m.target_id === bot.id))
      .map((bot) => '@' + bot.name)
      .sort((a, b) => b.length - a.length)
    if (!names.length) return [{ text: message.body, mention: false }]
    const pattern = names.map((name) => name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')
    return message.body
      .split(new RegExp('(' + pattern + ')', 'g'))
      .map((text, i) => ({ text, mention: i % 2 === 1 }))
  })
</script>

<p class="whitespace-pre-wrap break-words leading-relaxed">
  {#each parts as part}{#if part.mention}<span
        class="inline-flex items-center gap-1 rounded-full bg-primary/10 px-1 text-primary"
      >
        <BotAvatar shape="classic" color="aqua" class="size-3.5" />{part.text}
      </span>{:else}{part.text}{/if}{/each}
</p>
