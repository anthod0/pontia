<script lang="ts">
  import { onDestroy, type Snippet } from 'svelte'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import BoxArrowUpIcon from 'phosphor-svelte/lib/BoxArrowUpIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import PushPinSlashIcon from 'phosphor-svelte/lib/PushPinSlashIcon'
  import { t } from '$lib/i18n'

  let { pinned, archived, busy, menu, pin, archive, children }: {
    pinned: boolean
    archived: boolean
    busy: boolean
    menu: () => void
    pin: () => void
    archive: () => void
    children: Snippet
  } = $props()

  let start: PointerEvent | null = null
  let timer: ReturnType<typeof setTimeout>
  let suppress = false
  let threshold = $state(Infinity)
  let distance = $state(0)
  let dragging = $state(false)
  const left = $derived(distance < 0)
  const progress = $derived(Math.min(1, Math.abs(distance) / threshold))
  const ready = $derived(progress === 1)

  function cancel() {
    clearTimeout(timer)
    start = null
    dragging = false
  }
  onDestroy(cancel)

  function down(event: PointerEvent) {
    if (!event.isPrimary || event.button !== 0) return
    cancel()
    suppress = false
    if (event.clientX < 40 || event.clientX > window.innerWidth - 40) return
    start = event
    threshold = Math.min((event.currentTarget as HTMLElement).clientWidth * 0.2, 72)
    timer = setTimeout(() => {
      suppress = true
      cancel()
      navigator.vibrate?.(15)
      menu()
    }, 500)
  }

  function move(event: PointerEvent) {
    if (!start || event.pointerId !== start.pointerId) return
    const dx = event.clientX - start.clientX
    if (!dragging) {
      const dy = Math.abs(event.clientY - start.clientY)
      if (Math.max(Math.abs(dx), dy) <= 8) return
      suppress = true
      clearTimeout(timer)
      if (busy || dy >= Math.abs(dx)) return cancel()
      const surface = event.currentTarget as HTMLElement
      surface.setPointerCapture(event.pointerId)
      dragging = true
      distance = 0
    }
    const alreadyReady = ready && left === (dx < 0)
    const excess = Math.abs(dx) - threshold
    distance = excess > 0 ? Math.sign(dx) * (threshold + Math.min(excess / 4, 24)) : dx
    if (!alreadyReady && ready) navigator.vibrate?.(10)
  }

  function up(event: PointerEvent) {
    if (!start || event.pointerId !== start.pointerId) return
    const dx = event.clientX - start.clientX
    const commit = dragging && !busy && Math.abs(dx) >= threshold
    cancel()
    if (commit) (dx < 0 ? pin : archive)()
  }
</script>

<div data-session-swipe class="relative overflow-hidden">
  {#if distance}
    {@const Icon = left ? (pinned ? PushPinSlashIcon : PushPinIcon) : (archived ? BoxArrowUpIcon : ArchiveIcon)}
    <div aria-hidden="true" class="absolute inset-0 flex items-center {left ? 'justify-end bg-primary text-primary-foreground dark:text-background' : 'bg-warning/25 text-foreground'}">
      <span class="flex flex-col items-center text-center text-[11px] leading-3 font-medium" style:width="{threshold}px" style:opacity={progress}
        style:scale={0.8 + progress * 0.2}>
        <Icon class="size-5" weight={ready ? 'fill' : 'regular'} />
        {left ? $t(pinned ? 'sessions.unpin' : 'sessions.pin') : $t(archived ? 'common.unarchive' : 'common.archive')}
      </span>
    </div>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="relative touch-pan-y select-none transition-transform motion-reduce:transition-none"
    style:transition-duration={dragging ? '0ms' : '220ms'}
    style:transition-timing-function={ready ? 'ease-out' : 'cubic-bezier(.2,.9,.3,1.2)'}
    style:transform={`translateX(${dragging ? distance : 0}px)`}
    ontransitionend={(event) => { if (!dragging && event.target === event.currentTarget) distance = 0 }}
    onpointerdown={down} onpointermove={move} onpointerup={up}
    onpointercancel={cancel} onpointerleave={() => { if (!dragging) cancel() }}
    onclickcapture={(event) => {
      if (!suppress) return
      event.preventDefault()
      event.stopPropagation()
      suppress = false
    }}>
    {@render children()}
  </div>
</div>
