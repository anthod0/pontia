<script lang="ts">
  import { base } from '$app/paths'
  let { title, text }: { title: string; text: string } = $props()
</script>

<iframe
  {title}
  src={base + '/file-preview.htm'}
  onload={(event) => {
    const shell = (event.currentTarget as HTMLIFrameElement).contentDocument
    shell?.dispatchEvent(new CustomEvent('preview-html', { detail: text }))
  }}
  class="block size-full border-0 bg-white"></iframe>
