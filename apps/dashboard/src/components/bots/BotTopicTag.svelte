<script lang="ts">
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import type { BotTopicRef } from '../../api/types'
  import { openBotView } from '../../features/bots/topicRoute'
  const stack = useMobileStack()
  let { topic, botId, message, plain = false }: { plain?: boolean; topic: BotTopicRef; botId: string; message: string } = $props()
</script>

<button
  type="button"
  class={plain ? "inline-flex max-w-full items-center gap-1 text-muted-foreground hover:underline touch-target:min-h-11" : "inline-flex max-w-full items-center gap-1 rounded-chip bg-muted px-2 py-0.5 text-xs text-muted-foreground transition-colors hover:bg-border hover:text-heading"}
  onclick={() => {
    const go = () => openBotView(botId, { topic: topic.id, message })
    if (stack?.layers.length) stack.back(go)
    else void go()
  }}
>
  <span>#</span><span class="truncate">{topic.title}</span>
</button>
