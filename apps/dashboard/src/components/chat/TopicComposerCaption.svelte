<script lang="ts">
  import type { Snippet } from 'svelte'
  import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon'
  import HashIcon from 'phosphor-svelte/lib/HashIcon'
  import { t } from '$lib/i18n'

  let { title, id, onclose, mobile = false, expand }: { mobile?: boolean; expand?: Snippet; title: string; id: string; onclose: () => void } = $props()
</script>

<div class={['flex min-w-0 shrink-0 items-center text-13 leading-5 text-muted-foreground', !mobile && 'gap-1.5']} {title}>
  <span class={['inline-grid shrink-0 place-items-center', mobile ? 'w-11' : 'w-3']} aria-hidden="true"><HashIcon weight="bold" class="size-3.5 text-primary" /></span>
  <span class={['truncate', mobile && 'flex-1 pl-1 pr-2']} aria-hidden="true">{title}</span>
  <span {id} class="sr-only">{$t('bots.toTopic', { topic: title })}</span>
  {@render expand?.()}
  <button data-topic-caption-close type="button" class={mobile ? 'mobile-caption-action' : 'relative ml-auto -mr-1 grid size-5 shrink-0 place-items-center rounded-full text-muted-foreground/60 before:absolute before:-inset-1.5 hover:bg-foreground/8 hover:text-foreground focus-visible:text-foreground focus-visible:ring-2 focus-visible:ring-primary focus-visible:outline-none pointer-coarse:mr-0 pointer-coarse:size-6 pointer-coarse:before:-inset-2.5'}
    aria-label={$t('nav.backToChat')} title={$t('nav.backToChat')} onclick={onclose}>
    <ArrowLeftIcon class={mobile ? 'size-4' : 'size-3 pointer-coarse:size-[13px]'} />
  </button>
</div>
