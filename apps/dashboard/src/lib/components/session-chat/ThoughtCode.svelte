<script lang="ts">
  import { highlightCodeLines } from '$lib/components/ai-elements/message/markdownHighlighter'
  import { textFileLanguage } from '$lib/downloads/textPreview'
  import { numberedCode } from './toolDetail'
  let {
    source,
    path,
    start = 1,
    edit = false,
  }: { source: string; path: string; start?: number; edit?: boolean } = $props()
  const code = $derived(numberedCode(source, start, edit))
  const html = $derived(
    highlightCodeLines(code.rows.map((row) => row.text).join('\n'), textFileLanguage(path)),
  )
  const digits = $derived(code.rows.reduce((max, row) => Math.max(max, String(row.number).length), 0))
</script>

{#if code.intro}<p class="whitespace-pre-wrap px-3 py-2 text-muted-foreground">{code.intro}</p>{/if}
{#if code.rows.length}<div class="shiki py-2">
    {#each code.rows as row, i}
      <div class="flex">
        <span
          class={[
            'shrink-0 select-none pr-2 text-right tabular-nums text-muted-foreground/60',
            digits < 3 ? 'w-7' : digits < 5 ? 'w-9' : 'w-11',
          ]}
        >
          {row.number}
        </span><code class="min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere] pr-2">
          {#if html}{@html html[i]}{:else}{row.text}{/if}
        </code>
      </div>
    {/each}
  </div>{/if}
