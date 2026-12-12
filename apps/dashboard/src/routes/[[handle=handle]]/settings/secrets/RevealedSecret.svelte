<script lang="ts">
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import { Button } from '$lib/components/ui/button'
  import { createCopyFeedback } from '$lib/copyFeedback.svelte'
  import { t } from '$lib/i18n'

  let { value }: { value: string } = $props()
  const feedback = createCopyFeedback()
  const label = $derived($t(feedback.confirmed ? 'common.copied' : 'secrets.copyValue'))
</script>

<div class="col-span-full flex min-w-0 items-start gap-1 text-muted-foreground">
  <pre class="max-h-36 min-w-0 overflow-auto font-mono text-xs leading-6 text-foreground [scrollbar-width:none]">{value}</pre>
  <Button size="icon-xs" variant="ghost" aria-label={label} title={label} onclick={() => feedback.copy(value)}>
    {#if feedback.confirmed}<CheckIcon class="size-4 text-success" />{:else}<CopyIcon class="size-3.5" />{/if}
  </Button>
</div>
