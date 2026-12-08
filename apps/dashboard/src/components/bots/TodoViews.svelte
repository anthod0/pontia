<script lang="ts">
  import type { Snippet } from 'svelte'
  import CountedTabsList from '$lib/components/CountedTabsList.svelte'
  import * as Tabs from '$lib/components/ui/tabs'
  import { t } from '$lib/i18n'
  import type { Bot, BotMessage } from '../../api/types'
  import ResolvedTodos from './ResolvedTodos.svelte'
  let { count, groups, pending, status, showBot = false, onjump, oncontext, onreopen }: {
    count: number
    groups: { bot: Bot; items: BotMessage[] }[]
    pending: Snippet
    status?: Snippet
    showBot?: boolean
    onjump: (bot: Bot, item: BotMessage) => void
    oncontext: (bot: Bot, item: BotMessage) => void
    onreopen: (bot: Bot, item: BotMessage) => void
  } = $props()

  const resolved = $derived(groups.reduce((sum, group) => sum + group.items.length, 0))
</script>

<Tabs.Root value="pending" class="min-w-0 gap-3">
  <CountedTabsList label={$t('bots.todos')} tabs={[
    { value: 'pending', label: $t('bots.pending'), count },
    { value: 'resolved', label: $t('bots.resolved'), count: resolved },
  ]} />
  <Tabs.Content value="pending">{@render pending()}</Tabs.Content>
  <Tabs.Content value="resolved"><ResolvedTodos {groups} {status} {showBot} {onjump} {oncontext} {onreopen} /></Tabs.Content>
</Tabs.Root>
