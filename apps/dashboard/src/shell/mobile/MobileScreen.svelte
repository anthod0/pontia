<script lang="ts">
  import type { Snippet } from 'svelte'
  import { edgeSwipeBack } from '$lib/mobile/gestures'
  import { provideMobileHeader, useMobileHeader } from './header'
  import MobileHeader from './MobileHeader.svelte'
  let { singleLine = false, title, subtitle, back, backLabel, modal = false, children }: { singleLine?: boolean; title: string; subtitle?: string; modal?: boolean; back: () => void; backLabel?: string; children: Snippet } = $props()
  const { title: customTitle, action } = provideMobileHeader(useMobileHeader().switchDevice)
</script>

<section class="mobile-screen absolute inset-0 z-20 flex flex-col bg-surface" data-modal={modal} use:edgeSwipeBack={modal ? undefined : back}>
  <MobileHeader customTitle={$customTitle} action={$action} {singleLine} {title} {subtitle} {back} {backLabel} {modal} />
  <div class="min-h-0 flex-1 overflow-y-auto px-4 pb-4 [touch-action:pan-y_pinch-zoom]">{@render children()}</div>
</section>
