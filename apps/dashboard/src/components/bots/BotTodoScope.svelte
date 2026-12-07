<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  let { topicId, scope = $bindable() }: { topicId: string; scope: string | null } = $props()
</script>

<div class="mb-3 flex w-fit gap-1 rounded-chip bg-muted p-1" role="group" aria-label={$t('bots.todos')}>
  {#each [topicId, null] as option}
    <Button
      size="xs"
      variant="ghost"
      class={['rounded-chip', scope === option && 'bg-popover shadow-sm']}
      aria-pressed={scope === option}
      onclick={() => (scope = option)}
    >
      {$t(option ? 'botTopics.scope' : 'botTopics.all')}
    </Button>
  {/each}
</div>
