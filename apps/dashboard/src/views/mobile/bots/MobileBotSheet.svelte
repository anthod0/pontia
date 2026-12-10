<script lang="ts">
  import type { Snippet } from 'svelte'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  let { open = $bindable(false), title, subtitle, header, height, class: className, children }: { open: boolean; title?: string; subtitle?: string; header?: Snippet; height?: '85dvh' | '92dvh'; class?: string; children: Snippet } = $props()
</script>

<Sheet.Root bind:open>
  <BottomSheet
    data-mobile-bot-sheet
    class={[className, height && 'px-0', header && '[&>[data-slot=sheet-close]]:top-[30px]']}
    style={height ? 'height:' + height : undefined}
    onInteractOutside={(event) => {
      if (event.target instanceof Element && event.target.closest('[data-sonner-toast]')) event.preventDefault()
    }}
    dismiss={() => (open = false)}
    aria-describedby={undefined}
  >
    {#if header}<div class="flex min-h-14 shrink-0 items-center gap-2 pl-4 pr-16">{@render header()}</div>
    {:else if title}<div class={['flex shrink-0 items-center gap-2 py-3 pr-14', height ? 'border-b px-4' : 'px-0']}><Sheet.Title class="min-w-0 wrap-anywhere text-lg font-semibold">{title}</Sheet.Title>{#if subtitle}<span class="truncate text-13 text-muted-foreground">{subtitle}</span>{/if}</div>{/if}
    <div class={['min-h-0 overflow-auto overscroll-contain pb-3', height && 'flex flex-1 flex-col pb-0']}>{@render children()}</div>
  </BottomSheet>
</Sheet.Root>
