<script lang="ts">
  import { getContext } from 'svelte'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { readPreview } from '$lib/downloads/preview'
  import { deviceContext } from '../../../../device/context'
  import type { DeviceRuntime } from '../../../../device/runtime'
  import ImageLightbox from '../../../../components/chat/ImageLightbox.svelte'
  import { externalImage, localImagePath } from './markdownImage'

  let { href = '', alt = '', title, width, height, sessionId, document }: {
    href?: string
    alt?: string
    title?: string | null
    width?: number
    height?: number
    sessionId?: string
    document?: string | null
  } = $props()

  const device = getContext<DeviceRuntime | undefined>(deviceContext)
  const remote = $derived(externalImage(href))
  const path = $derived(localImagePath(href))
  let host: HTMLSpanElement
  let linked = $state(false)
  let consent = $state<URL | null>(null)
  let src = $state<string>()
  let enlarged = $state(false)
  let failed = $state(false)

  $effect(() => {
    linked = !!host.closest('a')
    src = undefined
    failed = enlarged = false
    const controller = new AbortController()
    const { signal } = controller
    let objectURL: string | undefined
    let observer: IntersectionObserver | undefined

    async function load(request: Promise<Response>) {
      try {
        const blob = await request.then(readPreview)
        if (signal.aborted) return
        if (blob) src = objectURL = URL.createObjectURL(blob)
        else failed = true
      } catch {
        if (!signal.aborted) failed = true
      }
    }

    if (remote && consent === remote) {
      // oxlint-disable-next-line no-restricted-globals -- External images must never use device credentials or the device tunnel.
      void load(fetch(remote, { signal, referrerPolicy: 'no-referrer', credentials: 'omit', redirect: 'error' }))
    } else if (device && sessionId && document && path) {
      const args = [sessionId, document, path, signal] as const
      observer = new IntersectionObserver(entries => {
        if (!entries.some(entry => entry.isIntersecting) || signal.aborted) return
        observer?.disconnect()
        void load(device.fileApi.markdownImage(...args))
      })
      observer.observe(host)
    }
    return () => {
      observer?.disconnect()
      controller.abort()
      if (objectURL) URL.revokeObjectURL(objectURL)
    }
  })
</script>

{#snippet picture(url: string)}
  <img src={url} {alt} title={title ?? undefined} {width} {height} class="max-h-[60vh] max-w-full object-contain" onerror={() => failed = true} />
{/snippet}

<span bind:this={host} class="inline-block max-w-full align-middle [overflow-wrap:anywhere]">
  {#if src && !failed}
    {#if linked}
      {@render picture(src)}
    {:else}
      <button type="button" class="block max-w-full cursor-zoom-in" aria-label={$t('files.enlargeNamed', {name: alt || href})} onclick={() => enlarged = true}>
        {@render picture(src)}
      </button>
      {#if enlarged}
        <ImageLightbox bind:open={enlarged} images={[{ name: alt || href, src }]} />
      {/if}
    {/if}
  {:else if remote && !linked && !failed && consent !== remote}
    <span class="flex max-w-full flex-wrap items-center gap-3 rounded-item border bg-muted/30 p-3">
      <span class="min-w-0 flex-1">
        {#if alt}<span class="block font-medium">{alt}</span>{/if}
        <span class="block text-xs text-muted-foreground">{remote.hostname}</span>
      </span>
      <Button variant="outline" size="sm" onclick={() => consent = remote}>{$t('files.loadImage')}</Button>
    </span>
  {:else}
    {alt || path?.split('/').pop() || remote?.hostname || '—'}
  {/if}
</span>
