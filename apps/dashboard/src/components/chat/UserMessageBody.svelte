<script lang="ts">
  import type { Snippet } from 'svelte'
  import { MessageResponse } from '$lib/components/ai-elements/message'
  import { parseSourceHeader } from '$lib/sourceHeader'
  import { parseWorkflowReferences, type WorkflowReference } from '../../features/workflows/reference'

  let { content, message, workflow, quoteSource = false, sourceLine = true }: {
    content: string
    message: string
    workflow?: Snippet<[WorkflowReference]>
    quoteSource?: boolean
    /** Shows the raw source header line; Session pages render it as a SourceHeader instead. */
    sourceLine?: boolean
  } = $props()

  const header = $derived(parseSourceHeader(message)?.line ?? null)
  const body = $derived(header ? content.slice(header.length).replace(/^[ \t]*(?:\r?\n){1,2}/, '') : content)
  const parts = $derived(workflow ? parseWorkflowReferences(body) : [{ kind: 'text' as const, text: body }])
</script>

{#if header && sourceLine}
  <div class="mb-2 whitespace-pre-wrap font-mono text-xs text-muted-foreground [overflow-wrap:anywhere]" data-bot-quote-source={quoteSource || undefined}>{header}</div>
{/if}
{#each parts as part}
  {#if part.kind === 'workflow' && workflow}
    {@render workflow(part.workflow)}
  {:else if part.kind === 'text' && part.text.trim()}
    <MessageResponse content={part.text} markdown={!!header} variant="user" class="size-auto [overflow-wrap:anywhere]" data-bot-quote-source={quoteSource || undefined} />
  {/if}
{/each}
