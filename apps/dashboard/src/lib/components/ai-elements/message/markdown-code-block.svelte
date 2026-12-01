<script lang="ts">
  import { t } from '$lib/i18n'
  import { getAbortSignal, onDestroy } from 'svelte'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import { copyText } from '$lib/copyText'
  import { highlightMarkdownCode } from './markdownHighlighter'
  import { resolvedTheme } from '$lib/theme'
  import { Button } from '$lib/components/ui/button'
  import { renderMermaid } from './mermaidDiagram'
  import { getMarkdownRenderContext } from './markdownRenderContext'
  import { highlightMarkdownCodeAsync } from './markdownHighlighterAsync'

  interface Props {
    lang: string
    raw: string
    text: string
  }

  let { lang, text, raw }: Props = $props()
  let copied = $state(false)
  let copiedResetTimer: ReturnType<typeof setTimeout> | null = null
  let deferredHighlight = $state<string | null>(null)
  const deferHeavyRendering = getMarkdownRenderContext()?.deferHeavyRendering ?? false
  const highlightedCode = $derived(deferHeavyRendering ? deferredHighlight : highlightMarkdownCode(text, lang))
  const language = $derived(languageLabel(lang))

  let diagram = $state<{ text: string; src: string; width: number } | null>(null)
  let showSource = $state(false)
  let block: HTMLDivElement
  let heavyContentVisible = $state(!deferHeavyRendering)
  // Marked also emits a code token for an unfinished streaming fence.
  const closedDiagram = $derived.by(() => {
    if (language !== 'mermaid') return false
    const fence = /^ {0,3}(`{3,}|~{3,})/.exec(raw)?.[1]
    return fence && new RegExp(`\\n {0,3}${fence}${fence[0]}*[ \\t]*\\n*$`).test(raw)
  })
  const rendered = $derived(closedDiagram && diagram?.text === text ? diagram : null)

  $effect(() => {
    if (!deferHeavyRendering || heavyContentVisible) return
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some(entry => entry.isIntersecting)) return
      heavyContentVisible = true
      observer.disconnect()
    })
    observer.observe(block)
    return () => observer.disconnect()
  })

  $effect(() => {
    if (!deferHeavyRendering) return
    if (!heavyContentVisible) return
    const source = text
    const sourceLanguage = lang
    const signal = getAbortSignal()
    deferredHighlight = null
    highlightMarkdownCodeAsync(source, sourceLanguage, signal).then((html) => {
      if (!signal.aborted) deferredHighlight = html
    })
  })

  $effect(() => {
    if (!closedDiagram || !heavyContentVisible) return
    const source = text
    const signal = getAbortSignal()
    const ready = deferHeavyRendering ? waitForIdle(signal) : Promise.resolve()
    ready.then(() => renderMermaid(source, $resolvedTheme, signal)).then(
      (result) => { if (!signal.aborted) diagram = { text: source, ...result } },
      () => { if (!signal.aborted) diagram = null },
    )
  })

  onDestroy(() => {
    if (copiedResetTimer) clearTimeout(copiedResetTimer)
  })

  async function copyCode(): Promise<void> {
    const didCopy = await copyText(text.replace(/\n$/, ''))
    if (!didCopy) return

    copied = true
    if (copiedResetTimer) clearTimeout(copiedResetTimer)
    copiedResetTimer = setTimeout(() => {
      copied = false
      copiedResetTimer = null
    }, 1600)
  }

  function languageLabel(value: string): string {
    const normalized = value.trim().toLowerCase() || 'text'
    if (normalized === 'md') return 'markdown'
    if (normalized === 'py') return 'python'
    if (normalized === 'js') return 'javascript'
    return normalized
  }

  function waitForIdle(signal: AbortSignal): Promise<void> {
    return new Promise((resolve, reject) => {
      const id = requestIdleCallback(() => resolve(), { timeout: 1000 })
      signal.addEventListener('abort', () => {
        cancelIdleCallback(id)
        reject(signal.reason)
      }, { once: true })
    })
  }
</script>

<div bind:this={block} class="my-4 w-full max-w-full overflow-hidden rounded-item border border-border bg-muted" data-code-block>
  <div class="flex items-center justify-between gap-3 px-3 py-1.5 font-mono text-11 text-muted-foreground" data-code-block-header>
    <span class="mr-auto truncate font-medium uppercase tracking-wide">{language}</span>
    {#if rendered}
      <Button size="xs" variant="ghost" onclick={() => showSource = !showSource}>
        {showSource ? $t('chat.showDiagram') : $t('chat.showDiagramSource')}
      </Button>
    {/if}
    <button
      type="button"
      class="inline-flex items-center gap-1.5 rounded-tooltip px-2 py-1 text-xs font-medium text-muted-foreground transition hover:bg-background hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      aria-label={copied ? $t('chat.codeCopied') : $t('chat.copyCode')}
      title={copied ? $t('chat.codeCopied') : $t('chat.copyCode')}
      onclick={copyCode}
    >
      {#if copied}
        <CheckIcon class="size-3.5" /> <span>{$t('common.copied')}</span>
      {:else}
        <CopyIcon class="size-3.5" /> <span>{$t('common.copy')}</span>
      {/if}
    </button>
  </div>
  <div class="max-w-full overflow-x-auto" data-code-block-body>
    {#if rendered && !showSource}
      <div class="w-max min-w-full bg-background p-3"><img class="mx-auto max-w-none" src={rendered.src} width={rendered.width} alt={$t('chat.mermaidDiagram')} /></div>
    {:else}
      <div class="markdown-code-highlight min-w-full font-mono text-xs leading-relaxed">
        {#if highlightedCode}
          {@html highlightedCode}
        {:else}
          <pre class="shiki shiki-fallback"><code>{text}</code></pre>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .markdown-code-highlight :global(pre.shiki) {
    min-width: 100%;
    width: max-content;
    margin: 0;
    padding: 1rem;
    background-color: transparent !important;
  }

  .markdown-code-highlight :global(pre.shiki code) {
    display: block;
    min-width: 100%;
    padding: 0;
    background: transparent;
  }

</style>
