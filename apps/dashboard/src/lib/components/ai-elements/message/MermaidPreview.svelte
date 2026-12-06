<script lang="ts">
  import Panzoom, { type PanzoomObject } from '@panzoom/panzoom'
  import { useTranslator } from '$lib/i18n/context'
  import { Button } from '$lib/components/ui/button'
  import MagnifyingGlassPlusIcon from 'phosphor-svelte/lib/MagnifyingGlassPlusIcon'
  import MagnifyingGlassMinusIcon from 'phosphor-svelte/lib/MagnifyingGlassMinusIcon'
  import ArrowCounterClockwiseIcon from 'phosphor-svelte/lib/ArrowCounterClockwiseIcon'
  import DownloadSimpleIcon from 'phosphor-svelte/lib/DownloadSimpleIcon'
  import ArrowsOutIcon from 'phosphor-svelte/lib/ArrowsOutIcon'
  import ArrowsInIcon from 'phosphor-svelte/lib/ArrowsInIcon'

  const t = useTranslator()

  let { svg }: { svg: string } = $props()
  let preview: HTMLDivElement
  let host: HTMLDivElement
  let panzoom: PanzoomObject | null = null
  let nativeFullscreen = $state(false)
  let fallbackFullscreen = $state(false)
  const fullscreen = $derived(nativeFullscreen || fallbackFullscreen)

  $effect(() => {
    const document = new DOMParser().parseFromString(svg, 'image/svg+xml')
    const root = document.documentElement
    if (root.localName !== 'svg') throw new Error('Invalid Mermaid SVG')

    root.setAttribute('role', 'img')
    root.setAttribute('aria-label', $t('chat.mermaidDiagram'))
    root.setAttribute('preserveAspectRatio', 'xMidYMid meet')
    root.classList.add('mermaid-svg')
    const mounted = window.document.importNode(root, true) as unknown as SVGSVGElement
    host.replaceChildren(mounted)

    panzoom?.destroy()
    panzoom = Panzoom(mounted, {
      animate: true,
      duration: 180,
      maxScale: 5,
      minScale: 0.5,
      overflow: 'hidden',
      panOnlyWhenZoomed: true,
      step: 0.25,
      touchAction: 'pan-y',
    })

    return () => {
      panzoom?.destroy()
      panzoom = null
      host.replaceChildren()
    }
  })

  $effect(() => {
    const update = () => {
      nativeFullscreen = document.fullscreenElement === preview
      if (nativeFullscreen) fallbackFullscreen = false
    }
    document.addEventListener('fullscreenchange', update)
    return () => document.removeEventListener('fullscreenchange', update)
  })

  $effect(() => {
    if (!fallbackFullscreen) return
    const close = (event: KeyboardEvent) => {
      if (event.key === 'Escape') fallbackFullscreen = false
    }
    document.addEventListener('keydown', close)
    return () => document.removeEventListener('keydown', close)
  })

  function handleWheel(event: WheelEvent): void {
    if (!fullscreen && !event.ctrlKey && !event.metaKey) return
    event.preventDefault()
    panzoom?.zoomWithWheel(event)
  }

  function reset(): void {
    panzoom?.reset({ animate: true })
  }

  function download(): void {
    const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }))
    const anchor = document.createElement('a')
    anchor.href = url
    anchor.download = 'mermaid-diagram.svg'
    anchor.click()
    URL.revokeObjectURL(url)
  }

  async function toggleFullscreen(): Promise<void> {
    if (fallbackFullscreen) {
      fallbackFullscreen = false
      return
    }
    if (nativeFullscreen) {
      await document.exitFullscreen()
      return
    }
    try {
      await preview.requestFullscreen()
    } catch {
      fallbackFullscreen = true
    }
  }
</script>

<div bind:this={preview} class="mermaid-preview flex min-h-0 flex-col bg-background" class:fullscreen-fallback={fallbackFullscreen} data-mermaid-preview>
  <div class="flex items-center justify-end gap-0.5 border-b border-border px-2 py-1.5">
    <Button size="icon-xs" variant="ghost" aria-label={$t('chat.mermaidZoomOut')} title={$t('chat.mermaidZoomOut')} onclick={() => panzoom?.zoomOut()}>
      <MagnifyingGlassMinusIcon />
    </Button>
    <Button size="icon-xs" variant="ghost" aria-label={$t('chat.mermaidZoomIn')} title={$t('chat.mermaidZoomIn')} onclick={() => panzoom?.zoomIn()}>
      <MagnifyingGlassPlusIcon />
    </Button>
    <Button size="icon-xs" variant="ghost" aria-label={$t('chat.mermaidReset')} title={$t('chat.mermaidReset')} onclick={reset}>
      <ArrowCounterClockwiseIcon />
    </Button>
    <div class="mx-1 h-4 w-px bg-border"></div>
    <Button size="icon-xs" variant="ghost" aria-label={$t('chat.mermaidDownload')} title={$t('chat.mermaidDownload')} onclick={download}>
      <DownloadSimpleIcon />
    </Button>
    <Button size="icon-xs" variant="ghost" aria-label={fullscreen ? $t('chat.mermaidExitFullscreen') : $t('chat.mermaidFullscreen')} title={fullscreen ? $t('chat.mermaidExitFullscreen') : $t('chat.mermaidFullscreen')} onclick={() => void toggleFullscreen()}>
      {#if fullscreen}<ArrowsInIcon />{:else}<ArrowsOutIcon />{/if}
    </Button>
  </div>
  <div class="mermaid-viewport grid min-h-72 flex-1 cursor-grab place-items-center overflow-hidden p-4 active:cursor-grabbing" onwheel={handleWheel}>
    <div bind:this={host} class="mermaid-host flex max-h-full w-full items-center justify-center"></div>
  </div>
</div>

<style>
  .mermaid-host :global(.mermaid-svg) {
    display: block;
    width: auto;
    max-width: 100%;
    max-height: 28rem;
  }

  .mermaid-preview:fullscreen {
    height: 100%;
    width: 100%;
  }

  .mermaid-preview.fullscreen-fallback {
    position: fixed;
    inset: 0;
    z-index: var(--layer-modal);
    height: 100%;
    width: 100%;
  }

  .mermaid-preview:fullscreen .mermaid-viewport,
  .mermaid-preview.fullscreen-fallback .mermaid-viewport {
    min-height: 0;
  }

  .mermaid-preview:fullscreen .mermaid-host :global(.mermaid-svg),
  .mermaid-preview.fullscreen-fallback .mermaid-host :global(.mermaid-svg) {
    max-height: calc(100vh - 4rem);
  }
</style>
