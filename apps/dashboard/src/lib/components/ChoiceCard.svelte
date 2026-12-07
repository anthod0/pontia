<script lang="ts">
  import type { Snippet } from 'svelte'
  import * as RadioGroup from '$lib/components/ui/radio-group'

  let { value, disabled = false, label, description, badge }: {
    value: string
    disabled?: boolean
    label: string
    description?: string | null
    badge?: Snippet
  } = $props()
</script>

<label class="flex cursor-pointer items-start gap-3 rounded-item border p-3 has-data-[state=checked]:border-primary has-data-[state=checked]:bg-selected has-disabled:cursor-not-allowed has-disabled:opacity-55">
  <RadioGroup.Item {value} {disabled} class="mt-0.5" />
  <span class="min-w-0 flex-1">
    <span class="flex items-center gap-2 text-sm font-medium text-heading">{label}{@render badge?.()}</span>
    {#if description}<span class="mt-0.5 block text-xs text-muted-foreground" class:text-destructive={disabled}>{description}</span>{/if}
  </span>
</label>
