<script lang="ts">
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import HashIcon from 'phosphor-svelte/lib/HashIcon'
  import { t } from '$lib/i18n'

  let { title, id, onclose, class: spacing }: { title: string; id: string; onclose: () => void; class?: string } = $props()
</script>

<div class={['flex min-w-0 shrink-0 items-center gap-1.5 text-13 leading-5 text-muted-foreground', spacing]} {title}>
  <span class="inline-grid w-3 shrink-0 place-items-center" aria-hidden="true"><HashIcon weight="bold" class="size-3.5 text-primary" /></span>
  <span class="truncate" aria-hidden="true">{title}</span>
  <span {id} class="sr-only">{$t('bots.toTopic', { topic: title })}</span>
  <button type="button" class="relative ml-auto -mr-1 grid size-5 shrink-0 place-items-center rounded-full text-muted-foreground/60 before:absolute before:-inset-1.5 hover:bg-foreground/8 hover:text-foreground focus-visible:text-foreground focus-visible:ring-2 focus-visible:ring-primary focus-visible:outline-none pointer-coarse:mr-0 pointer-coarse:size-6 pointer-coarse:before:-inset-2.5"
    aria-label={$t('nav.backToChat')} title={$t('nav.backToChat')} onclick={onclose}>
    <XIcon class="size-3 pointer-coarse:size-[13px]" />
  </button>
</div>
