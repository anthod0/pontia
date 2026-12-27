<script module lang="ts">
  const options = ['all', 'enabled', 'disabled'] as const
  export type Status = (typeof options)[number]
</script>

<script lang="ts">
  import { t } from '$lib/i18n'
  let { rows, value, onchange }: { rows: { enabled: boolean }[]; value: Status; onchange: (status: Status) => void } = $props()
  const enabled = $derived(rows.filter(row => row.enabled).length)
  const counts = $derived({ all: rows.length, enabled, disabled: rows.length - enabled })
</script>

<div class="flex gap-1 rounded-action bg-muted p-1">
  {#each options as option}
    <button
      class="min-h-8 rounded-action px-2 text-13 text-muted-foreground aria-pressed:bg-card aria-pressed:text-foreground aria-pressed:shadow-xs"
      aria-pressed={value === option}
      onclick={() => onchange(option)}
    >
      {$t(`schedule.${option}`)} {counts[option]}
    </button>
  {/each}
</div>
