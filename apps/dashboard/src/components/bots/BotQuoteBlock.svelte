<script lang="ts">
  import { t } from '$lib/i18n'
  import { quoteSummary, quoteText, type BotQuote } from '$lib/botQuote'
  import ArrowElbowDownRightIcon from 'phosphor-svelte/lib/ArrowElbowDownRightIcon'
  import FileIcon from 'phosphor-svelte/lib/FileIcon'
  import QuoteThumbnail from './QuoteThumbnail.svelte'

  let { quote, speaker, image = null, onjump, missing = false, busy = false }: {
    quote: BotQuote
    speaker: string
    /** The quoted file when it may be a previewable image. */
    image?: { sessionId: string; path: string } | null
    onjump?: () => void
    missing?: boolean
    busy?: boolean
  } = $props()
  const text = $derived(quoteText(quote))
  const summary = $derived(quoteSummary(quote))
  const label = $derived($t('bots.quoteFrom', { speaker, text }))
</script>

<!-- max-w-sm keeps a long quote from widening a short message to full width. -->
<button
  type="button"
  data-bot-quote-jump
  class="group/quote mb-1.5 flex h-5 w-full max-w-sm min-w-0 items-center gap-1.5 rounded-tooltip text-left text-13 leading-5 text-muted-foreground outline-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring disabled:cursor-default [.mobile-shell_&]:relative [.mobile-shell_&]:mb-1 [.mobile-shell_&]:h-6 [.mobile-shell_&]:before:absolute [.mobile-shell_&]:before:-inset-y-2.5 [.mobile-shell_&]:before:inset-x-0"
  aria-label={label}
  title={`${speaker}: ${text}`}
  aria-busy={busy}
  disabled={missing}
  onclick={onjump}
>
  <ArrowElbowDownRightIcon
    weight="bold"
    aria-hidden="true"
    class="size-3 shrink-0 group-[:enabled:hover]/quote:text-primary group-[:enabled:hover]/quote:[&_path]:stroke-current [&_path]:stroke-[24]"
  />
  <span class="max-w-[40%] shrink-0 truncate font-medium text-foreground">{speaker}</span>
  {#if image}
    <QuoteThumbnail sessionId={image.sessionId} path={image.path} class="size-5 rounded-tooltip ring-1 ring-inset ring-black/7 dark:ring-white/9" />
  {:else if quote.kind === 'file'}
    <FileIcon class="size-3.5 shrink-0" aria-hidden="true" />
  {/if}
  <span class={['min-w-0 truncate', busy && 'animate-pulse']}>{summary}</span>
</button>
