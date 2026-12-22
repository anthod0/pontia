<script lang="ts">
  import { base } from '$app/paths'
  import { prepareHtmlPreview, type HtmlBundle, type PreviewContext } from '../../lib/downloads/htmlPreviewAssets'

  let { title, text, device, sessionId, basePath }: PreviewContext & { title: string; text: string } = $props()
  let shell = $state.raw<Document>()
  let bundle = $state.raw<HtmlBundle>()

  $effect(() => {
    const controller = new AbortController()
    const { signal } = controller
    bundle = undefined
    const original = text
    prepareHtmlPreview(text, { device, sessionId, basePath }, signal).then(
      (result) => { if (!signal.aborted) bundle = result },
      () => { if (!signal.aborted) bundle = { html: original, assets: [] } },
    )
    return () => controller.abort()
  })

  $effect(() => {
    if (shell && bundle) shell.dispatchEvent(new CustomEvent('preview-html', { detail: bundle }))
  })
</script>

<iframe
  {title}
  src={base + '/file-preview.htm'}
  onload={(event) => { shell = (event.currentTarget as HTMLIFrameElement).contentDocument ?? undefined }}
  class="block size-full border-0 bg-white"></iframe>
