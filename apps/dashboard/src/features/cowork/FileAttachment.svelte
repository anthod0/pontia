<script lang="ts">
  import { Skeleton } from '$lib/components/ui/skeleton'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import DownloadSimpleIcon from 'phosphor-svelte/lib/DownloadSimpleIcon'
  import { showErrorToast } from '$lib/errorToast'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import MediaPreview from '../../components/chat/MediaPreview.svelte'
  import { readOfficePreview, type OfficePreview } from '$lib/downloads/officePreview'
  import { IMAGE_PREVIEW_LIMIT, mediaType, readPreview, readPreviewBlob } from '$lib/downloads/preview'
  import { textPreviewLimit, usesPreviewFrame, readTextPreview, textFileLanguage } from '$lib/downloads/textPreview'
  import { highlightMarkdownCode } from '$lib/components/ai-elements/message/markdownHighlighter'
  import { formatSize } from '../../components/chat/AttachmentTile.svelte'
  import { fileKindOf, isPdf, officeFormat } from '../../components/chat/fileKind'
  import MarkdownFilePreview from '../../components/chat/MarkdownFilePreview.svelte'
  import StructuredFilePreview from '../../components/chat/StructuredFilePreview.svelte'
  import DelimitedTablePreview from '../../components/chat/DelimitedTablePreview.svelte'
  import PdfFilePreview from '../../components/chat/PdfFilePreview.svelte'
  import HtmlFilePreview from '../../components/chat/HtmlFilePreview.svelte'
  import { useCowork } from './context'
  import type { AttachmentSummary } from './types'

  let { teamId, file, image, preview }: { teamId: string; file: AttachmentSummary; image: boolean; preview: (id: string, url?: string) => void } = $props()
  const access = useCowork()
  const pdfFile = $derived(isPdf(file.filename))
  let pdf = $state.raw<Blob | null>(null)
  const format = $derived(officeFormat(file.filename))
  let office = $state.raw<OfficePreview>(null)
  const kind = $derived(fileKindOf(file.filename))
  const media = $derived(mediaType(file.filename))
  const small = $derived(file.size_bytes <= textPreviewLimit(file.filename))
  const extension = $derived(file.filename.lastIndexOf('.') > 0 ? file.filename.split('.').at(-1)?.toUpperCase() : '')
  const language = $derived(textFileLanguage(file.filename))
  let card: HTMLElement
  let visible = $state(false)
  let open = $state(false)
  let url = $state('')
  let content = $state<string | null>(null)
  let error = $state('')
  let attempt = $state(0)

  $effect(() => {
    if (!image) return
    const observer = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting) {
        visible = true
        observer.disconnect()
      }
    })
    observer.observe(card)
    return () => observer.disconnect()
  })
  $effect(() => {
    if (image ? !visible : !open || media) return
    void attempt
    const controller = new AbortController()
    const signal = controller.signal
    const raster = image
    content = null
    error = ''
    office = null
    const officeType = format
    const previewPdf = pdfFile
    if ((officeType || previewPdf) && file.size_bytes > IMAGE_PREVIEW_LIMIT) {
      error = 'The preview limit is 25 MiB. Download the file to open it.'
      return
    }
    let objectUrl = ''
    void access.readFile(teamId, file.id, signal).then(async response => {
      if (raster) {
        const blob = await readPreview(response)
        if (!blob) throw new Error('Image preview unavailable')
        if (!signal.aborted) {
          objectUrl = URL.createObjectURL(blob)
          url = objectUrl
        }
      } else if (officeType) {
        const result = await readOfficePreview(response, officeType, signal)
        if (signal.aborted) return
        if (!result) error = 'The preview limit is 25 MiB. Download the file to open it.'
        office = result
      } else if (previewPdf) {
        const blob = await readPreviewBlob(response, 'application/pdf')
        if (signal.aborted) return
        if (!blob) error = 'The preview limit is 25 MiB. Download the file to open it.'
        pdf = blob
      } else {
        const text = await readTextPreview(response, file.filename)
        if (!signal.aborted) content = text
      }
    }).catch(cause => { if (!signal.aborted) error = officeType || previewPdf ? 'Unable to preview this document. Download the original to open it.' : String(cause) })
    return () => {
      controller.abort()
      pdf = null
      office = null
      if (objectUrl) URL.revokeObjectURL(objectUrl)
      url = ''
    }
  })
  function download() {
    void access.downloadFile(teamId, file.id).catch(showErrorToast)
  }
  function openFile() {
    if (image) preview(file.id, url)
    else if (media || pdfFile || format || (small && kind.text)) open = true
    else download()
  }
</script>

<div bind:this={card} class="my-1 flex w-fit max-w-full items-center gap-1 rounded-item border bg-card p-1 text-card-foreground">
  <button type="button" class="flex min-w-0 items-center gap-2 rounded-item p-1 text-left hover:bg-muted" onclick={openFile}>
    <span class={['grid size-12 shrink-0 place-items-center overflow-hidden rounded-item', kind.tone]}>
      {#if url}<img src={url} alt="" class="size-full object-cover" />
      {:else}<kind.icon class="size-6" />{/if}
    </span>
    <span class="grid min-w-0"><strong class="truncate text-sm">{file.filename}</strong><small class="truncate text-muted-foreground">{formatSize(file.size_bytes)} · {extension || file.content_type}</small></span>
  </button>
  <Button variant="ghost" size="icon-sm" aria-label={'Download ' + file.filename} onclick={download}><DownloadSimpleIcon /></Button>
</div>
<Dialog.Root bind:open>
  {#if open}<Dialog.Content class="flex max-h-[85dvh] flex-col sm:max-w-3xl" aria-describedby={undefined}>
    <Dialog.Title class="truncate pr-8">{file.filename}</Dialog.Title>
    {#if media}
      <MediaPreview name={file.filename} size={file.size_bytes} read={signal => access.readFile(teamId, file.id, signal)} />
    {:else}
      <div class="min-h-0 overflow-auto">
        {#if pdf}
          <div class="flex h-[60dvh] flex-col"><PdfFilePreview openLabel="Open in new tab" blob={pdf} title={file.filename} /></div>
        {:else if office}
          {@const View = office.View}
          <div class="flex h-[60dvh] flex-col"><View document={office.document} /></div>
        {:else if error && (format || pdfFile)}<p role="alert" class="py-6 text-sm text-muted-foreground">{error}</p>
        {:else if error}<ErrorToast message={error} retry={() => attempt++} />
        {:else if content === null}<Skeleton role="status" aria-label="Loading preview" class="h-[45dvh] w-full" />
        {:else if language === 'markdown'}<MarkdownFilePreview content={content} autoLoadImages={false} />
        {:else if language === 'json' || language === 'yaml'}<StructuredFilePreview source={content} format={language} />
        {:else if usesPreviewFrame(file.filename)}<div class="h-[60dvh]"><HtmlFilePreview title={file.filename} text={content} /></div>
        {:else if /\.(csv|tsv)$/i.test(file.filename)}<DelimitedTablePreview text={content} delimiter={/\.csv$/i.test(file.filename) ? ',' : '\t'} />
        {:else}<div class="font-mono text-xs">{@html highlightMarkdownCode(content, language)}</div>{/if}
      </div>
    {/if}
    <Button variant="outline" class="self-end" onclick={download}><DownloadSimpleIcon />Download</Button>
  </Dialog.Content>{/if}
</Dialog.Root>
