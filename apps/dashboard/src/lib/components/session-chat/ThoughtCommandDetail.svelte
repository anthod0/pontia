<script lang="ts">
  import ThoughtDetailFrame from './ThoughtDetailFrame.svelte'
  import type { SessionChatThoughtStep } from '$lib/session-chat/sessionChat'
  let { step, open }: { step: SessionChatThoughtStep; open: boolean } = $props()
  function tidy(text = '') {
    return text
      .replaceAll('\r\n', '\n')
      .replace(/^[^\S\n]+$/gm, '')
      .replace(/^\n+|\n+$/g, '')
      .replace(/\n{3,}/g, '\n\n')
  }
</script>

<ThoughtDetailFrame
  {step}
  {open}
  command
  stream
  failed={step.executionStatus === 'failed' || (!step.executionStatus && step.result?.status === 'error')}
  input={step.content}
  inputLabel="chat.copyCommand"
  process={tidy(step.processOutput?.text)}
  result={tidy(step.result?.content)}
  truncated={step.result?.truncated || step.processOutput?.truncated}
>
  {#snippet prefix()}<span aria-hidden="true" class="select-none text-muted-foreground">$</span>{/snippet}
  {#snippet header()}<code title={step.content}>{step.content}</code>{/snippet}
</ThoughtDetailFrame>
