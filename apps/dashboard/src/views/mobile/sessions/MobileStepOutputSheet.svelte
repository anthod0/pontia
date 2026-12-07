<script lang="ts">
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { t } from '$lib/i18n'
  import { managedToolUseTitle, type SessionChatThoughtStep } from '$lib/session-chat/sessionChat'
  import ThoughtExecution from '$lib/components/session-chat/ThoughtExecution.svelte'
  import ThoughtCommandDetail from '$lib/components/session-chat/ThoughtCommandDetail.svelte'
  import ThoughtPlanEntries from '$lib/components/session-chat/ThoughtPlanEntries.svelte'
  let { step, close }: { step: SessionChatThoughtStep; close: () => void } = $props()
</script>

<Sheet.Root
  open
  onOpenChange={(open) => {
    if (!open) close()
  }}
>
  <BottomSheet dismiss={close} aria-describedby={undefined}>
    <Sheet.Title class="truncate py-3 pr-10 font-semibold"
      >{step.managedToolUse ? managedToolUseTitle(step.managedToolUse, $t) : step.title}</Sheet.Title
    >
    {#if step.managedToolUse?.input.type === 'bash'}
      <ThoughtCommandDetail {step} open />
    {:else if step.managedToolUse?.input.type === 'plan'}
      <div class="min-w-0 text-sm leading-5">
        <ThoughtPlanEntries entries={step.managedToolUse.input.entries} />
      </div>
    {:else}
      <div class="overflow-auto rounded-item bg-muted p-3 text-xs">
        <pre class="whitespace-pre-wrap break-words">{step.managedToolUse?.input.type === 'web_search' ? step.managedToolUse.input.query : step.content}</pre>
        {#if step.executionStatus}
          <ThoughtExecution {step} />
        {:else if step.result}
          <pre class="mt-3 whitespace-pre-wrap break-words">{step.result.content}</pre>
        {/if}
      </div>
    {/if}
  </BottomSheet>
</Sheet.Root>
