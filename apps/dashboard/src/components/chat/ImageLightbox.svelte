<script lang="ts">
  import { untrack, type Snippet } from 'svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { t } from '$lib/i18n'
  import * as Dialog from '$lib/components/ui/dialog/index.js'
  import { Lightbox } from 'picola/svelte'
  import 'picola/picola.css'
  import XIcon from 'phosphor-svelte/lib/XIcon'

  export type LightboxImage = { name: string; src: string | null }

  let { open = $bindable(false), index = $bindable(0), images, label, actions, children }: {
    open?: boolean
    index?: number
    images: LightboxImage[]
    label?: string
    actions?: Snippet<[(afterClose: () => void) => void]>
    /** Shown over the active image while its `src` is null, such as a loading or error state. */
    children?: Snippet
  } = $props()

  const stack = useMobileStack()
  $effect(() => {
    if (!open || !stack) return
    const id = untrack(() => stack.open({ dismiss: () => open = false }))
    return () => stack.release(id)
  })

  let loaded = $state<string[]>([])
  let afterClose: (() => void) | undefined

  function closeWith(action: () => void) {
    afterClose = action
    open = false
  }

  function restoreFocus() {
    loaded = []
    if (afterClose) {
      // Dialog restores the opener synchronously after onCloseAutoFocus returns.
      queueMicrotask(afterClose)
      afterClose = undefined
    }
  }

  const active = $derived(images[index])
  const slides = $derived(images.map(image => ({ src: image.src ?? '', alt: image.name })))
</script>

<Dialog.Root bind:open>
  <Dialog.Content onCloseAutoFocus={restoreFocus} class="inset-0 block max-h-none overflow-hidden max-w-none translate-none rounded-none bg-black/90 p-0 text-white ring-0 sm:max-w-none" showCloseButton={false}>
    <Dialog.Title class="sr-only">{active.name}</Dialog.Title>
    <Lightbox
      inline
      dismiss={{ drag: true, pinch: false }}
      onclose={() => open = false}
      onload={({ index, slide }) => loaded[index] = slide.src}
      onerror={({ index }) => delete loaded[index]}
      bind:index
      {slides}
      zoom={{ max: 8 }}
      labels={{ dialog: label ?? active.name, zoom: $t('files.toggleZoom'), prev: $t('files.previousImage'), next: $t('files.nextImage') }}
    >
      {#snippet toolbar()}
        {#if active.src && loaded[index] === active.src}
          {@render actions?.(closeWith)}
        {/if}
        <Dialog.Close class="pcl__button" aria-label={$t('common.close')}><XIcon class="size-5" /></Dialog.Close>
      {/snippet}
    </Lightbox>
    {#if !active.src}
      <div class="pointer-events-none absolute inset-0 flex items-center justify-center p-8 text-center">
        <div class="pointer-events-auto flex flex-col items-center gap-4">{@render children?.()}</div>
      </div>
    {/if}
  </Dialog.Content>
</Dialog.Root>
