<script lang="ts">
  import { t } from '$lib/i18n'
  import { readPreview } from '$lib/downloads/preview'
  import { onDestroy, type Snippet } from 'svelte'
  import ImageLightbox from './ImageLightbox.svelte'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'

  let { files, read, children }: {
    files: { id: string; name: string }[]
    read: (id: string, signal: AbortSignal) => Promise<Response>
    children: Snippet<[(id: string, url?: string) => void]>
  } = $props()

  let open = $state(false)
  let index = $state(0)
  let urls = $state<Record<string, string>>({})
  let error = $state('')
  const owned = new Set<string>()
  onDestroy(() => { for (const url of owned) URL.revokeObjectURL(url) })
  function preview(id: string, url?: string) {
    index = files.findIndex(file => file.id === id)
    if (url) urls[id] = url
    open = true
  }

  $effect(() => {
    const id = files[index]?.id
    error = ''
    if (!open || !id || urls[id]) return
    const controller = new AbortController()
    void read(id, controller.signal).then(readPreview).then(blob => {
      if (controller.signal.aborted) return
      if (!blob) { error = $t('files.previewNotImage'); return }
      const url = URL.createObjectURL(blob)
      owned.add(url)
      urls[id] = url
    }).catch(cause => { if (!controller.signal.aborted) error = String(cause) })
    return () => controller.abort()
  })
</script>

{@render children(preview)}
{#if files[index]}
  <ImageLightbox bind:open bind:index images={files.map(file => ({ name: file.name, src: urls[file.id] ?? null }))}>
    {#if error}<p role="alert">{error}</p>
    {:else}<CircleNotchIcon class="size-6 animate-spin" role="status" aria-label={$t('files.loadingPreview')} />{/if}
  </ImageLightbox>
{/if}
