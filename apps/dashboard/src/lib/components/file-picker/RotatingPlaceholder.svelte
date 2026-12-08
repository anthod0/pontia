<script lang="ts">
  import { onMount } from 'svelte'
  import { fly } from 'svelte/transition'
  import { prefersReducedMotion } from 'svelte/motion'

  let { items, class: className }: { items: string[], class: string } = $props()
  let root: HTMLDivElement
  let index = $state(0)
  let inView = $state(false)
  let pageVisible = $state(false)

  onMount(() => {
    const observer = new IntersectionObserver(([entry]) => { inView = entry.isIntersecting })
    observer.observe(root)
    pageVisible = !document.hidden
    return () => observer.disconnect()
  })

  $effect(() => {
    if (!inView || !pageVisible || prefersReducedMotion.current) return
    const timer = window.setInterval(() => { index = (index + 1) % items.length }, 4000)
    return () => window.clearInterval(timer)
  })
</script>

<svelte:document onvisibilitychange={() => { pageVisible = !document.hidden }} />
<div bind:this={root} aria-hidden="true" class={['pointer-events-none absolute inset-0 text-muted-foreground', className]}>
  <div class="grid overflow-hidden">
    {#key prefersReducedMotion.current ? 0 : index}
      <span class="col-start-1 row-start-1 truncate"
        in:fly={{ y: 6, duration: prefersReducedMotion.current ? 0 : 200 }}
        out:fly={{ y: -6, duration: prefersReducedMotion.current ? 0 : 200 }}>{items[prefersReducedMotion.current ? 0 : index]}</span>
    {/key}
  </div>
</div>
