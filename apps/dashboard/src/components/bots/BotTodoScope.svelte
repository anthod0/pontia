<script lang="ts">
  import * as Tabs from '$lib/components/ui/tabs'
  import CountedTabsList from '$lib/components/CountedTabsList.svelte'
  import { t } from '$lib/i18n'
  let { topicId, scope = $bindable(), onPopover = false }: {
    topicId: string
    scope: string | null
    onPopover?: boolean
  } = $props()
</script>

<Tabs.Root value={scope === topicId ? 'topic' : 'all'} onValueChange={value => (scope = value === 'topic' ? topicId : null)}>
  <CountedTabsList label={$t('botTopics.scope')} {onPopover} tabs={[
    { value: 'topic', label: $t('botTopics.scope') },
    { value: 'all', label: $t('common.all') },
  ]} />
</Tabs.Root>
