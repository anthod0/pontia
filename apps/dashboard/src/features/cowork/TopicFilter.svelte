<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import type { TopicStatus } from './types'
  const options: TopicStatus[] = ['open', 'closed']
  let {status, select}: {status: TopicStatus; select: (status: TopicStatus) => void} = $props()
</script>

<div role="group" aria-label={$t('cowork.topicStatus')} class="inline-flex gap-1">
  {#each options as value (value)}
    <Button size="sm" variant={value === status ? 'secondary' : 'ghost'} aria-pressed={value === status}
      onclick={() => select(value)}>{$t(value === 'open' ? 'cowork.openTopics' : 'cowork.closedTopics')}</Button>
  {/each}
</div>
