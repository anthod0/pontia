<script lang="ts">
  import { untrack } from 'svelte'
  import FileIcon from 'phosphor-svelte/lib/FileIcon'
  import { canPreviewImage } from '$lib/downloads/preview'
  import { useDeviceRuntime } from '../../device/context'

  /** A quoted image's preview, or the file icon while it loads or when it cannot show. */
  let { sessionId, path, alt = '', class: className = '', lazy = false }: { sessionId: string; path: string; alt?: string; class?: string; lazy?: boolean } = $props()
  const device = useDeviceRuntime()
  let url = $state<string | null>(null)
  let visible = $state(false)

  function observe(node: HTMLElement) {
    if (!lazy) {
      visible = true
      return
    }
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some(entry => entry.isIntersecting)) return
      visible = true
      observer.disconnect()
    })
    observer.observe(node)
    return { destroy: () => observer.disconnect() }
  }

  $effect(() => {
    if (!visible) return
    const target = path
    let alive = true
    url = null
    async function load() {
      const info = lazy ? await device.fileApi.pathFileInfo(sessionId, target) : null
      if (!alive || (info && !canPreviewImage(info))) return
      const value = info
        ? await device.previews.imageUrl(sessionId, target, info.etag ?? undefined)
        : await device.previews.imageUrl(sessionId, target)
      if (alive) url = value
      else device.previews.release(value)
    }
    untrack(() => load()).catch(() => {})
    return () => {
      alive = false
      device.previews.release(url)
    }
  })
</script>

<span use:observe class={['relative grid shrink-0 place-items-center overflow-hidden', className]}>
  {#if url}
    <img src={url} {alt} class="absolute inset-0 size-full rounded-tooltip object-cover" data-quote-thumbnail />
  {:else}
    <FileIcon class="size-3.5 shrink-0" />
  {/if}
</span>
