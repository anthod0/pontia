<script lang="ts">
  import { onDestroy, type Snippet } from 'svelte'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import DownloadSimpleIcon from 'phosphor-svelte/lib/DownloadSimpleIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import { t } from '$lib/i18n'
  import { downloads } from '$lib/downloads/manager'
  import { PREVIEW_TYPES } from '$lib/downloads/preview'
  import { isImagePath } from '$lib/downloads/localFilePath'
  import { toast } from 'svelte-sonner'
  import { ApiError } from '../../api/errors'
  import { useDeviceRuntime } from '../../device/context'
  import { useFilePreview } from './filePreviewContext'
  import { canPreviewText } from './fileKind'
  import ImageLightbox from './ImageLightbox.svelte'

  type ImageFailure = { kind: 'missing' | 'notImage' } | { kind: 'failed'; message: string }
  let { sessionId, children }: {
    sessionId: string
    children: Snippet<[(path: string, anchor?: string | null, parents?: string[]) => void]>
  } = $props()
  const device = useDeviceRuntime()
  const preview = useFilePreview()
  let path = $state('')
  const name = $derived(path.split('/').at(-1) || '/')
  let pending: AbortController | undefined
  let enlarged = $state(false)
  let imageUrl = $state<string | null>(null)
  let failure = $state<ImageFailure | null>(null)
  let request: AbortController | undefined

  onDestroy(() => {
    pending?.abort()
    request?.abort()
    if (imageUrl) URL.revokeObjectURL(imageUrl)
  })

  $effect(() => {
    if (!enlarged) request?.abort()
  })

  async function open(next: string, anchor?: string | null, parents?: string[]) {
    preview.pendingInspection?.abort()
    const controller = new AbortController()
    preview.pendingInspection = pending = controller
    try {
      const inspection = await device.fileApi.inspectPath(sessionId, next, controller.signal)
      if (controller.signal.aborted) return
      path = next
      if (inspection.kind === 'file') {
        if (PREVIEW_TYPES.has(inspection.media_type) || isImagePath(path)) return showImage()
        if (inspection.binary || !canPreviewText(name)) return download()
      }
      preview.open({ device, sessionId, path, anchor, inspection, parents })
    } catch (cause) {
      if (!controller.signal.aborted) toast.error(cause instanceof ApiError && cause.status === 404
        ? $t('files.missing') : cause instanceof Error ? cause.message : String(cause))
    }
  }

  function download() {
    downloads.start(device.id, sessionId, { path }, name)
  }

  function showImage() {
    enlarged = true
    if (imageUrl) URL.revokeObjectURL(imageUrl)
    imageUrl = null
    failure = null
    request?.abort()
    const controller = new AbortController()
    request = controller
    void device.previews.pathImagePreview(sessionId, path, controller.signal)
      .then(blob => {
        if (controller.signal.aborted) return
        if (blob) imageUrl = URL.createObjectURL(blob)
        else failure = { kind: 'notImage' }
      })
      .catch(cause => {
        if (controller.signal.aborted) return
        failure = cause instanceof ApiError && cause.status === 404
          ? { kind: 'missing' }
          : { kind: 'failed', message: cause instanceof Error ? cause.message : String(cause) }
      })
  }
</script>

{@render children(open)}
{#if enlarged}
  <ImageLightbox bind:open={enlarged} images={[{ name, src: imageUrl }]}>
    {#if failure}
      <p role="alert" class="max-w-md break-words">
        {failure.kind === 'failed' ? failure.message : $t(failure.kind === 'missing' ? 'files.missing' : 'files.previewNotImage')}
      </p>
      {#if failure.kind !== 'missing'}
        <Button size="sm" variant="secondary" onclick={download}>
          <DownloadSimpleIcon data-icon="inline-start" />{$t('files.download')}
        </Button>
      {/if}
    {:else}
      <CircleNotchIcon class="size-6 animate-spin" role="status" aria-label={$t('files.loadingPreview')} />
    {/if}
  </ImageLightbox>
{/if}
