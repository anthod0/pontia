<script lang="ts">
  import type { Snippet } from 'svelte'
  import ImageLightbox, { type LightboxImage } from './ImageLightbox.svelte'
  let { images, children }: {
    images: LightboxImage[]
    children: Snippet<[(src: string) => void]>
  } = $props()

  let open = $state(false)
  let index = $state(0)
  function preview(src: string) {
    index = images.findIndex(image => image.src === src)
    open = true
  }
</script>

<ul class="flex gap-3 px-3 pb-1 pt-3 max-sm:overflow-x-auto max-sm:[scrollbar-width:none] sm:flex-wrap">
  {@render children(preview)}
</ul>
{#if images[index]}<ImageLightbox bind:open bind:index {images} />{/if}
