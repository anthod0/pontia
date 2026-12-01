<script lang="ts">
  import type { Snippet } from 'svelte'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import type { LocalhostPreviewTarget } from '$lib/localhostPreview'

  let { target, open, title, children }: {
    target: LocalhostPreviewTarget
    open: (target: LocalhostPreviewTarget) => void
    title?: string | null
    children?: Snippet
  } = $props()
</script>

<a href={target.rawHref} {title} target="_blank" rel="noopener noreferrer" class="pr-[18px]" onclick={(event) => {
  event.preventDefault()
  open(target)
}}>
  {@render children?.()}<span class="relative select-none" aria-hidden="true">{'\u2060'}<ArrowSquareOutIcon class="absolute bottom-0.5 left-1 size-3.5" /></span>
</a>
