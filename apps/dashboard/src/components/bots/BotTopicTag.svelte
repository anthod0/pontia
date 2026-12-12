<script lang="ts">
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import type { BotTopicRef } from '../../api/types'
  import { openBotView } from '../../features/bots/topicRoute'
  const stack = useMobileStack()
  let { topic, botId, message, variant = 'search' }: { variant?: 'stream' | 'search' | 'plain'; topic: BotTopicRef; botId: string; message: string } = $props()
</script>

<button
  type="button"
  class={[
    'inline-flex items-center',
    variant === 'stream' ? 'group/topic max-w-48' : 'max-w-full',
    variant === 'plain' && 'text-muted-foreground hover:underline touch-target:min-h-11',
    variant === 'search' && 'rounded-chip bg-muted px-2 py-0.5 text-xs text-muted-foreground transition-colors hover:bg-border hover:text-heading',
  ]}
  onclick={() => {
    const go = () => openBotView(botId, { topic: topic.id, message })
    if (stack?.layers.length) stack.back(go)
    else void go()
  }}
>
  <span class={[
    'flex min-w-0 items-center gap-1',
    variant === 'stream' && 'h-7 rounded-item bg-muted px-2.5 text-13 text-heading transition-colors group-hover/topic:bg-border',
  ]}>
    <span class:text-muted-foreground={variant === 'stream'}>#</span>
    <span class="truncate">{topic.title}</span>
  </span>
</button>
