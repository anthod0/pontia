<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'

  let { blob, title, openLabel }: { blob: Blob; title: string; openLabel: string } = $props()
  let url = $state('')

  $effect(() => {
    const src = URL.createObjectURL(blob)
    url = src
    return () => URL.revokeObjectURL(src)
  })
</script>

{#if url}
  {#if navigator.pdfViewerEnabled !== false}
    <iframe {title} src={url} class="min-h-0 w-full flex-1 border-0"></iframe>
  {/if}
  <div class="my-auto flex justify-center p-2">
    <Button href={url} target="_blank" rel="noopener noreferrer" variant="outline" size="sm">
      <ArrowSquareOutIcon />{openLabel}
    </Button>
  </div>
{/if}
