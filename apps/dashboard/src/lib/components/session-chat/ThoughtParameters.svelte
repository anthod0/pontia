<script lang="ts">
  import { t } from '$lib/i18n'
  let { raw }: { raw: string } = $props()
  const entries = $derived.by(() => {
    try {
      const value = JSON.parse(raw)
      return value && typeof value === 'object' && !Array.isArray(value) ? Object.entries(value) : null
    } catch {
      return null
    }
  })
  let expanded = $state<string[]>([])
</script>

{#if entries?.length}
  <dl class="grid grid-cols-[fit-content(40%)_minmax(0,1fr)] gap-x-3 gap-y-1">
    {#each entries as [key, value] (key)}
      <dt class="text-muted-foreground">{key}</dt>
      <dd class="min-w-0">
        {#if typeof value === 'string'}
          {@const lines = value.split('\n').length}
          {@const folded = (lines > 3 || value.length > 240) && !expanded.includes(key)}
          <span class:line-clamp-3={folded}>{folded ? value.slice(0, 240) : value}</span>
          {#if folded}<button class="block text-primary" onclick={() => (expanded = [...expanded, key])}>
              {$t('chat.showValue', { count: lines })}
            </button>{/if}
        {:else}<span class:text-primary={value === null || typeof value !== 'object'}>
            {JSON.stringify(value)}
          </span>{/if}
      </dd>
    {/each}
  </dl>
{:else if entries}<span class="text-muted-foreground">{$t('chat.noArguments')}</span>
{:else}{raw}{/if}
