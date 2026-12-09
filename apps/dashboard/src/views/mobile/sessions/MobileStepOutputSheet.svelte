<script lang="ts">
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { t } from '$lib/i18n'
  import { managedToolUseTitle, type SessionChatThoughtStep } from '$lib/session-chat/sessionChat'
  import ThoughtToolDetail from '$lib/components/session-chat/ThoughtToolDetail.svelte'
  let { step, close, workspace }: { step: SessionChatThoughtStep; workspace: string | null; close: () => void } = $props()
</script>

<Sheet.Root
  open
  onOpenChange={(open) => {
    if (!open) close()
  }}
>
  <BottomSheet dismiss={close} aria-describedby={undefined}>
    <Sheet.Title class="truncate py-3 pr-10 font-semibold"
      >{step.managedToolUse?.input.type === 'web_search' ? step.managedToolUse.input.query : step.managedToolUse ? managedToolUseTitle(step.managedToolUse, $t) : step.title}</Sheet.Title
    >
    {#if step.kind === 'thinking'}
      <div class="overflow-auto rounded-item bg-muted p-3 text-xs"><pre class="whitespace-pre-wrap break-words">{step.content}</pre></div>
    {:else}
      <ThoughtToolDetail {step} open {workspace}/>
    {/if}
  </BottomSheet>
</Sheet.Root>
