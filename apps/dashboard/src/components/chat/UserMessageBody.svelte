<script lang="ts">
  import type { Snippet } from 'svelte'
  import { MessageResponse } from '$lib/components/ai-elements/message'
  import { parseWorkflowReferences, type WorkflowReference } from '../../features/workflows/reference'

  let { content, message, workflow, quoteSource = false }: {
    content: string
    message: string
    workflow?: Snippet<[WorkflowReference]>
    quoteSource?: boolean
  } = $props()

  function sourceHeader(text: string) {
    if (!/^<source[ \t]/.test(text)) return null
    const line = text.split('\n', 1)[0].trimEnd()
    if (!line.endsWith('/>')) return null
    const xml = new DOMParser().parseFromString(line, 'application/xml')
    if (xml.childNodes.length !== 1 || xml.documentElement.tagName !== 'source' || xml.documentElement.hasChildNodes()) return null
    return line
  }

  const header = $derived(sourceHeader(message))
  const body = $derived(header ? content.slice(header.length).replace(/^[ \t]*(?:\r?\n){1,2}/, '') : content)
  const parts = $derived(workflow ? parseWorkflowReferences(body) : [{ kind: 'text' as const, text: body }])
</script>

{#if header}
  <div class="mb-2 whitespace-pre-wrap font-mono text-xs text-muted-foreground [overflow-wrap:anywhere]" data-bot-quote-source={quoteSource || undefined}>{header}</div>
{/if}
{#each parts as part}
  {#if part.kind === 'workflow' && workflow}
    {@render workflow(part.workflow)}
  {:else if part.kind === 'text' && part.text.trim()}
    <MessageResponse content={part.text} markdown={!!header} variant="user" class="size-auto [overflow-wrap:anywhere]" data-bot-quote-source={quoteSource || undefined} />
  {/if}
{/each}
