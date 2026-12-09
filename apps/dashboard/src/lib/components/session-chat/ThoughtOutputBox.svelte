<script lang="ts">
  import type { Snippet } from 'svelte'
  import { t } from '$lib/i18n'
  let {
    content,
    open,
    stream = false,
    failed = false,
    truncated = false,
    children,
    action,
  }: {
    content: string
    open: boolean
    stream?: boolean
    failed?: boolean
    truncated?: boolean
    children: Snippet
    action?: Snippet
  } = $props()
  let more = $state(false)
  let viewport = $state<HTMLDivElement>()
  let scrolled = $state(false)
  $effect(() => {
    const node = viewport
    if (!open || !content || !node) return
    const follow = stream
    const frame = requestAnimationFrame(() => {
      if (follow) node.scrollTop = node.scrollHeight
      more = node.scrollHeight - node.clientHeight - node.scrollTop > 1
      scrolled = node.scrollTop > 0
    })
    const observer = new ResizeObserver(() => {
      more = node.scrollHeight - node.clientHeight - node.scrollTop > 1
    })
    observer.observe(node)
    return () => {
      cancelAnimationFrame(frame)
      observer.disconnect()
    }
  })
</script>

{#if content || truncated}
  <div
    class={[
      'group/detail relative rounded-item border bg-muted/60 dark:bg-muted/70',
      failed ? 'border-destructive/30' : 'border-border',
    ]}
  >
    {#if content}
      <div
        bind:this={viewport}
        onscroll={({ currentTarget: node }) => {
          scrolled = node.scrollTop > 0
          more = node.scrollHeight - node.clientHeight - node.scrollTop > 1
        }}
        class="max-h-64 overflow-auto sm:max-h-80"
        class:fade={stream && scrolled}
        class:more={!stream && more}
      >
        {@render children()}
      </div>
      {@render action?.()}
    {/if}
    {#if truncated}<div class="px-3 py-1 font-sans text-xs text-muted-foreground">
        {$t('chat.outputTruncated')}
      </div>{/if}
  </div>
{/if}

<style>
  .fade {
    mask-image: linear-gradient(to bottom, transparent, black 28px);
  }
  .more {
    mask-image: linear-gradient(to top, transparent, black 28px);
  }
</style>
