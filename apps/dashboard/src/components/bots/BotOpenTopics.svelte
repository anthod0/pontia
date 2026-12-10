<script lang="ts">
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import type { Bot } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { topicListOptions } from '../../features/bots/botTopicDetail.svelte'
  import { t } from '$lib/i18n'

  let { bot }: { bot: Bot } = $props()
  const device = useDeviceRuntime()
  const query = createInfiniteQuery(() => topicListOptions(device, bot.bot_id, 'open'), () => device.queryClient)
  $effect(() => {
    if (query.hasNextPage && !query.isFetching && !query.isError) void query.fetchNextPage()
  })
  export function topics() {
    return query.data?.pages.flatMap(page => page.topics) ?? []
  }
  export function pending() {
    return query.isPending
  }
  export function loaded() {
    return query.isSuccess && !query.hasNextPage
  }
</script>

{#if query.isError}
  <button class="px-2 text-xs" onclick={() => query.isFetchNextPageError ? query.fetchNextPage() : query.refetch()}>{bot.name} · {$t('common.retry')}</button>
{/if}
