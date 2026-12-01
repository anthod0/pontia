<script lang="ts">
  import MessageComposer from '../../src/components/chat/MessageComposer.svelte'
  import type { MessageMode } from '../../src/api/types'

  let {
    draftId,
    value = '',
    busy = false,
    onSubmit,
  }: {
    draftId: string
    value?: string
    busy?: boolean
    onSubmit: (message: string, mode: MessageMode) => boolean | Promise<boolean>
  } = $props()
  let quote = $state(true)
</script>

{#snippet quoteChip()}<span>Quoted message</span>{/snippet}

<MessageComposer
  {draftId}
  {value}
  {busy}
  prefix={quote ? quoteChip : undefined}
  onRemovePrefix={() => (quote = false)}
  {onSubmit}
/>
