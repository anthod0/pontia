<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { IMAGE_PREVIEW_LIMIT, mediaType, readPreviewBlob } from '$lib/downloads/preview'
  import { t } from '$lib/i18n'
  import DownloadSimpleIcon from 'phosphor-svelte/lib/DownloadSimpleIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'

  let { name, size, read, download, receiving = false }: {
    name: string
    size?: number
    read: (signal: AbortSignal) => Promise<Response>
    download?: () => void
    receiving?: boolean
  } = $props()

  let status = $state<'loading' | Blob | 'tooLarge' | 'failed' | 'ended'>('loading')
  let attempt = $state(0)

  $effect(() => {
    void attempt
    if (size !== undefined && size > IMAGE_PREVIEW_LIMIT) {
      status = 'tooLarge'
      return
    }
    const controller = new AbortController()
    status = 'loading'
    void read(controller.signal)
      .then(response => readPreviewBlob(response, mediaType(name)))
      .then(blob => {
        if (!controller.signal.aborted) status = blob ?? 'tooLarge'
      })
      .catch(() => {
        if (!controller.signal.aborted) status = 'failed'
      })
    return () => controller.abort()
  })

  function player(node: HTMLMediaElement, blob: Blob) {
    const src = URL.createObjectURL(blob)
    node.src = src
    return {
      destroy() {
        node.pause()
        node.removeAttribute('src')
        node.load()
        URL.revokeObjectURL(src)
      }
    }
  }
</script>

<div class="flex min-h-0 flex-1 flex-col items-center justify-center gap-4 p-4">
  {#if typeof status !== 'string'}
    {#if status.type.startsWith('video/')}
      <!-- svelte-ignore a11y_media_has_caption (user-provided file) -->
      <video use:player={status} controls playsinline aria-label={name} class="max-h-full w-full rounded-item bg-black" onended={() => status = 'ended'} onerror={() => status = 'failed'}></video>
    {:else}
      <audio use:player={status} controls aria-label={name} class="w-full max-w-lg" onended={() => status = 'ended'} onerror={() => status = 'failed'}></audio>
    {/if}
  {:else if status === 'loading'}
    <CircleNotchIcon class="size-6 animate-spin" role="status" aria-label={$t('files.loadingPreview')} />
  {:else if status === 'ended'}
    <Button variant="outline" onclick={() => attempt++}>{$t('files.reloadMedia')}</Button>
  {:else}
    <p role="alert" class="text-center text-sm">{$t(status === 'tooLarge' ? 'files.mediaTooLarge' : 'files.playbackFailed')}</p>
    {#if download}<Button size="sm" disabled={receiving} onclick={download}><DownloadSimpleIcon />{$t('files.download')}</Button>{/if}
  {/if}
</div>
