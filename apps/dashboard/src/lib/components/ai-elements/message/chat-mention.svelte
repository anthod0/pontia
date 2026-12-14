<script lang="ts">
  import { getContext } from 'svelte'
  import { chatMentionContext, type ChatMention } from '$lib/chatMention'
  import ChatMentionLabel from '$lib/components/ChatMentionLabel.svelte'

  let { kind, name }: ChatMention = $props()
  const mentions = getContext<(() => ChatMention[]) | undefined>(chatMentionContext)
  const match = $derived(mentions?.().find(item => item.kind === kind && item.name === name))
</script>

<span data-mention={kind} class="inline-flex max-w-full items-center gap-1 rounded-full border border-primary/20 bg-primary/10 py-px pl-1 pr-2 align-middle text-[0.93em] leading-[1.3] font-medium text-foreground">
  <ChatMentionLabel mention={match ?? { kind, name }} />
</span>
