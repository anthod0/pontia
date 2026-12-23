<script lang="ts">
  import { onDestroy, type Snippet } from 'svelte'
  import { tapFeedback } from './haptic'
  import { backEdge } from './gestures'

  let { width, actions, children, disabled = false, onfullswipe, onhold, oncontextmenu }: {
    width: number
    actions: Snippet<[boolean]>
    children: Snippet
    disabled?: boolean
    onfullswipe?: () => void
    onhold?: () => void
    oncontextmenu?: () => void
  } = $props()

  let row: HTMLDivElement
  let open = $state(false)
  let drag = $state<number | null>(null)
  let full = $state(false)
  const offset = $derived(drag ?? (open ? width : 0))
  let start: PointerEvent | null = null
  let timer: ReturnType<typeof setTimeout>
  let suppress = false

  function cancel() {
    clearTimeout(timer)
    start = null
    full = false
    drag = null
  }
  onDestroy(cancel)

  function close() {
    cancel()
    open = false
  }
  $effect(() => {
    if (disabled) close()
  })
  $effect(() => {
    if (!open) return
    function outside(event: Event) {
      if (!row.contains(event.target as Node)) close()
    }
    document.addEventListener('pointerdown', outside, true)
    document.addEventListener('click', outside, true)
    document.addEventListener('scroll', close, true)
    return () => {
      document.removeEventListener('pointerdown', outside, true)
      document.removeEventListener('click', outside, true)
      document.removeEventListener('scroll', close, true)
    }
  })

  function down(event: PointerEvent) {
    if (!event.isPrimary || event.button !== 0) return
    cancel()
    suppress = false
    if (disabled || (onfullswipe && event.pointerType !== 'touch') || event.clientX <= backEdge) return
    for (let node = event.target as HTMLElement; node !== event.currentTarget; node = node.parentElement!) {
      if (node.scrollWidth > node.clientWidth && ['auto', 'scroll'].includes(getComputedStyle(node).overflowX)) return
    }
    start = event
    if (onhold) timer = setTimeout(() => {
      suppress = true
      close()
      onhold?.()
    }, 500)
  }

  function move(event: PointerEvent) {
    if (!start || start.pointerId !== event.pointerId) return
    const dx = start.clientX - event.clientX
    const dy = Math.abs(event.clientY - start.clientY)
    if (drag === null) {
      if (Math.max(Math.abs(dx), dy) <= 8) return
      suppress = true
      clearTimeout(timer)
      if (dy >= Math.abs(dx)) return cancel()
      const surface = event.currentTarget as HTMLElement
      surface.setPointerCapture(event.pointerId)
    }
    if (onfullswipe) {
      const ready = dx > row.clientWidth * 0.6
      if (ready && !full) tapFeedback()
      full = ready
    }
    drag = full ? row.clientWidth : Math.max(0, Math.min(width, (open ? width : 0) + dx))
  }

  function up(event: PointerEvent) {
    if (!start || start.pointerId !== event.pointerId) return
    if (drag === null) return cancel()
    const dx = start.clientX - event.clientX
    const velocity = dx / Math.max(1, event.timeStamp - start.timeStamp)
    if (onfullswipe && full && dx > row.clientWidth * 0.6) {
      close()
      onfullswipe()
      return
    }
    open = onfullswipe
      ? velocity >= 0.5 || (velocity > -0.5 && drag > width * 0.4)
      : Math.abs(velocity) > 0.5 ? dx > 0 : drag > width / 2
    cancel()
  }

  function click(event: MouseEvent) {
    if (suppress || open) {
      event.preventDefault()
      event.stopPropagation()
      if (!suppress) close()
      suppress = false
    }
  }
</script>

<div bind:this={row} class={disabled ? 'contents' : 'relative overflow-hidden rounded-item'}>
  {#if offset}
    <div inert={!open} class="absolute inset-y-0 right-0 flex"
      style:width={(full ? offset : width) + 'px'} style:clip-path={`inset(0 0 0 ${full ? 0 : width - offset}px)`}
      onclickcapture={close}>
      {@render actions(full)}
    </div>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class={disabled ? 'contents' : 'relative touch-pan-y select-none transition-transform motion-reduce:transition-none'}
    data-swipe-open={open || undefined}
    style:transition-duration={drag !== null ? '0ms' : undefined}
    style:transform={disabled ? undefined : `translateX(${-offset}px)`}
    onpointerdown={down} onpointermove={move} onpointerup={up}
    onpointercancel={cancel} onpointerleave={() => { if (drag === null) cancel() }}
    onclickcapture={click}
    oncontextmenucapture={(event) => {
      if (!oncontextmenu) return
      event.preventDefault()
      if (suppress && event instanceof PointerEvent && event.pointerType === 'touch') return
      suppress = true
      close()
      oncontextmenu()
    }}>
    {@render children()}
  </div>
</div>
