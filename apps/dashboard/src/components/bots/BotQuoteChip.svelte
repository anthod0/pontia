<script lang="ts">
  import type { Snippet } from 'svelte'
  import { t } from '$lib/i18n'
  import { quoteSummary, quoteText, type BotQuote } from '$lib/botQuote'
  import FileIcon from 'phosphor-svelte/lib/FileIcon'
  import ArrowElbowDownRightIcon from 'phosphor-svelte/lib/ArrowElbowDownRightIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import QuoteThumbnail from './QuoteThumbnail.svelte'

  let { quote, speaker, image = null, expand, onremove }: {
    expand?: Snippet
    quote: BotQuote
    speaker: string
    /** The quoted file when it may be a previewable image. */
    image?: { sessionId: string; path: string } | null
    onremove: () => void
  } = $props()
  const text = $derived(quoteText(quote))
  const summary = $derived(quoteSummary(quote))
  const mobile = $derived(isMobileShell())
</script>

<div
  class={['flex min-w-0 items-center text-13 leading-5 text-muted-foreground', !mobile && 'h-5 gap-1.5']}
  title={mobile ? undefined : `${speaker}: ${text}`}
  data-bot-pending-quote
>
  <span class={['inline-grid shrink-0 place-items-center', mobile ? 'w-11' : 'w-3']} aria-hidden="true"><ArrowElbowDownRightIcon weight="bold" class="size-[12px] text-muted-foreground/70" /></span>
  <span class={mobile ? 'flex min-w-0 flex-1 items-center gap-1.5 pl-1 pr-2' : 'contents'}>
    <span class="max-w-[40%] shrink-0 truncate font-medium text-foreground">{speaker}</span>
    {#if image}
      <QuoteThumbnail sessionId={image.sessionId} path={image.path} class="size-5 rounded-tooltip ring-1 ring-inset ring-black/7 dark:ring-white/9" />
    {:else if quote.kind === 'file'}
      <FileIcon class="size-3.5 shrink-0" aria-hidden="true" />
    {/if}
    <span class="min-w-0 truncate">{summary}</span>
  </span>
  {@render expand?.()}
  <button
    type="button"
    class={mobile ? 'mobile-caption-action' : 'relative ml-auto -mr-1 grid size-5 shrink-0 place-items-center rounded-full text-muted-foreground/60 before:absolute before:-inset-1.5 hover:bg-foreground/8 hover:text-foreground focus-visible:text-foreground focus-visible:ring-2 focus-visible:ring-primary focus-visible:outline-none'}
    aria-label={$t('bots.removeQuote', { text })}
    onmousedown={event => event.preventDefault()}
    onclick={onremove}
  >
    <XIcon class={mobile ? 'size-4' : 'size-3'} />
  </button>
</div>
