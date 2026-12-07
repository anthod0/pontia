<script lang="ts">
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import type { BotTopicRef } from '../../api/types'
  import { avatarColors } from './avatar'
  import { openBotView } from '../../features/bots/topicRoute'
  const stack = useMobileStack()
  let { topic, botId, message }: { topic: BotTopicRef; botId: string; message: string } = $props()
</script>

<button
  type="button"
  style:--topic-color={avatarColors[topic.color]}
  class="inline-flex max-w-full items-center gap-1 rounded-chip bg-[color-mix(in_srgb,var(--topic-color)_12%,transparent)] px-2 py-0.5 text-xs hover:underline"
  onclick={() => {
    const go = () => openBotView(botId, { topic: topic.id, message })
    if (stack?.layers.length) stack.back(go)
    else void go()
  }}
>
  <span style:color="var(--topic-color)">#</span><span class="truncate">{topic.title}</span>
</button>
