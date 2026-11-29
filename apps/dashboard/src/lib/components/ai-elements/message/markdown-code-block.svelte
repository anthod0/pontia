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

  interface Props {
    lang: string
    raw: string
    text: string
  }

  let { lang, text, raw }: Props = $props()
  let copied = $state(false)
  let copiedResetTimer: ReturnType<typeof setTimeout> | null = null
  const highlightedCode = $derived(highlightMarkdownCode(text, lang))
  const language = $derived(languageLabel(lang))

  let diagram = $state<{ text: string; src: string; width: number } | null>(null)
  let showSource = $state(false)
  // Marked also emits a code token for an unfinished streaming fence.
  const closedDiagram = $derived.by(() => {
    if (language !== 'mermaid') return false
    const fence = /^ {0,3}(`{3,}|~{3,})/.exec(raw)?.[1]
    return fence && new RegExp(`\\n {0,3}${fence}${fence[0]}*[ \\t]*\\n*$`).test(raw)
  })
  const rendered = $derived(closedDiagram && diagram?.text === text ? diagram : null)

  $effect(() => {
    if (!closedDiagram) return
    const source = text
    const signal = getAbortSignal()
    renderMermaid(source, $resolvedTheme, signal).then(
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
</script>

<div class="my-4 w-full max-w-full overflow-hidden rounded-item border border-border bg-muted" data-code-block>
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
      <div class="markdown-code-highlight min-w-full font-mono text-xs leading-relaxed">{@html highlightedCode}</div>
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
