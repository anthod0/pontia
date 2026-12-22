<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { t } from '$lib/i18n'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import { useDeviceRuntime } from '../../device/context'
  import { ApiError, isAbortError } from '../../api/errors'
  import type { AttachedFile } from '../../api/types'
  import { ToolbarButton } from 'picola/svelte'
  import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon'
  import ImageLightbox from './ImageLightbox.svelte'

  /** Pages through `files`, which must all pass `canPreviewImage`, loading the active image and its neighbours. */
  let { sessionId, files, onquote, open = $bindable(false), index = $bindable(0) }: {
    sessionId: string
    onquote?: (path: string) => void
    files: AttachedFile[]
    open?: boolean
    index?: number
  } = $props()

  const device = useDeviceRuntime()
  let urls = $state<Record<string, string | null>>({})
  let errors = $state<Record<string, { message: string; retryable: boolean }>>({})
  const requested = new Map<string, Promise<string | null>>()
  const images = $derived(files.map(file => ({ name: file.name, src: urls[file.path] ?? null })))
  const active = $derived(files[index])

  $effect(() => {
    if (!open) return
    return () => {
      requested.clear()
      for (const url of Object.values(urls)) device.previews.release(url)
      urls = {}
      errors = {}
    }
  })

  $effect(() => {
    if (!open) return
    for (const file of files.slice(Math.max(0, index - 1), index + 2)) load(file)
  })

  function load(file: AttachedFile) {
    if (requested.has(file.path)) return
    const request = device.previews.imageUrl(sessionId, file.path)
    requested.set(file.path, request)
    void request.then(url => {
      if (requested.get(file.path) !== request) return device.previews.release(url)
      delete errors[file.path]
      urls[file.path] = url
      if (!url) errors[file.path] = { message: $t('files.previewNotImage'), retryable: false }
    }).catch(cause => {
      if (requested.get(file.path) !== request) return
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
    {#snippet actions(closeWith)}
      {#if onquote}
        {@const quote = onquote.bind(null, active.path)}
        <ToolbarButton label={$t('bots.quoteImage')} class="pcl__button w-auto! grid-flow-col items-center gap-1.5 rounded-full! px-3! text-sm font-medium" onclick={() => closeWith(quote)}>
          <ArrowBendUpLeftIcon class="size-4" />{$t('bots.quoteImage')}
        </ToolbarButton>
      {/if}
    {/snippet}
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
