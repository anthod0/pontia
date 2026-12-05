<script lang="ts">
  import { t } from '$lib/i18n';
  import * as Collapsible from '$lib/components/ui/collapsible/index.js'
  import { executionStatusLabels, type SessionChatThoughtStep } from '../../session-chat/sessionChat'

  let { step }: { step: SessionChatThoughtStep } = $props()
</script>

<div class="mb-2 ml-9 min-w-0 space-y-2 text-sm">
  <span class="text-muted-foreground" role="status">{$t(executionStatusLabels[step.executionStatus ?? 'generated'])}</span>
  {#if step.processOutput && (!step.result || step.processOutput.text !== step.result.content)}
    <Collapsible.Root open={!step.result}>
      <Collapsible.Trigger class="text-muted-foreground">{$t('chat.output')}{step.processOutput.truncated ? $t('chat.partialOutput') : ''}</Collapsible.Trigger>
      <Collapsible.Content>
        <pre class="max-h-96 overflow-auto whitespace-pre-wrap break-words font-mono">{step.processOutput.text}</pre>
      </Collapsible.Content>
    </Collapsible.Root>
  {/if}
  {#if step.result}
    <Collapsible.Root open>
      <Collapsible.Trigger class="text-muted-foreground">{step.result.status === 'error' ? $t('chat.errorResult') : $t('common.result')}{step.result.truncated ? $t('chat.truncated') : ''}</Collapsible.Trigger>
      <Collapsible.Content>
        <pre class="max-h-96 overflow-auto whitespace-pre-wrap break-words font-mono" class:text-destructive={step.result.status === 'error'}>{step.result.content}</pre>
      </Collapsible.Content>
    </Collapsible.Root>
  {/if}
</div>
