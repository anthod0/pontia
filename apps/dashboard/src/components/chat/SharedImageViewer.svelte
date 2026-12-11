<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { t } from '$lib/i18n'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import { useDeviceRuntime } from '../../device/context'
  import { ApiError, isAbortError } from '../../api/errors'
  import type { AttachedFile } from '../../api/types'
  import ImageLightbox from './ImageLightbox.svelte'

  /** Pages through `files`, which must all pass `canPreviewImage`, loading the active image and its neighbours. */
  let { sessionId, files, open = $bindable(false), index = $bindable(0) }: {
    sessionId: string
    files: AttachedFile[]
    open?: boolean
    index?: number
  } = $props()

  const device = useDeviceRuntime()
  let urls = $state<Record<string, string | null>>({})
  let errors = $state<Record<string, { message: string; retryable: boolean }>>({})
  const requested = new Set<string>()
  const images = $derived(files.map(file => ({ name: file.name, src: urls[file.path] ?? null })))
  const active = $derived(files[index])

  $effect(() => {
    if (!open) return
    for (const file of files.slice(Math.max(0, index - 1), index + 2)) load(file)
  })

  function load(file: AttachedFile) {
    if (requested.has(file.path)) return
    requested.add(file.path)
    void device.previews.imageUrl(sessionId, file.path).then(url => {
      delete errors[file.path]
      urls[file.path] = url
      if (!url) errors[file.path] = { message: $t('files.previewNotImage'), retryable: false }
    }).catch(cause => {
      requested.delete(file.path)
      if (isAbortError(cause)) return
      const missing = cause instanceof ApiError && cause.status === 404
      errors[file.path] = {
        message: missing ? $t('files.missing') : cause instanceof Error ? cause.message : String(cause),
        retryable: !missing,
      }
    })
  }
</script>

{#if active}
  <ImageLightbox bind:open bind:index {images} label={$t('files.sharedImage')}>
    {#if errors[active.path]}
      {#if !errors[active.path].retryable}
        <p role="alert" class="max-w-md break-words">{errors[active.path].message}</p>
      {:else}
        <ErrorToast message={errors[active.path].message} retry={() => { delete errors[active.path]; load(active) }} />
      {/if}
    {:else}
      <CircleNotchIcon class="size-6 animate-spin" role="status" aria-label={$t('files.loadingPreview')} />
    {/if}
  </ImageLightbox>
{/if}
