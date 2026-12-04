<script lang="ts">
  import type { Snippet } from 'svelte'
  import * as Tabs from '$lib/components/ui/tabs'
  import CountedTabsList from '$lib/components/CountedTabsList.svelte'

  let { pendingCount, mentionCount, deliveries, mentions }: {
    pendingCount: number
    mentionCount: number
    deliveries: Snippet
    mentions: Snippet
  } = $props()
</script>

<Tabs.Root value="pending" class="min-w-0 gap-3">
  <CountedTabsList label="Team messages" tabs={[
    { value: 'pending', label: 'Pending', count: pendingCount },
    { value: 'mentions', label: 'Mentions', count: mentionCount },
  ]} />
  <Tabs.Content value="pending" class="grid gap-2">{@render deliveries()}</Tabs.Content>
  <Tabs.Content value="mentions" class="grid gap-2">{@render mentions()}</Tabs.Content>
</Tabs.Root>
