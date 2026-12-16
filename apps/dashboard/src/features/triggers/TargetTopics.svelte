<script lang="ts">
  import {
    createInfiniteQuery,
    type InfiniteData,
    type CreateInfiniteQueryResult,
  } from '@tanstack/svelte-query'
  import type { SvelteMap } from 'svelte/reactivity'
  import { onMount } from 'svelte'
  import type { BotTopicListPage } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { topicListOptions } from '../bots/botTopicDetail.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  let {
    id,
    queries,
  }: { id: string; queries: SvelteMap<string, CreateInfiniteQueryResult<InfiniteData<BotTopicListPage>>> } =
    $props()
  const device = useDeviceRuntime()
  const query = createInfiniteQuery(
    () => topicListOptions(device, id, 'open'),
    () => device.queryClient,
  )
  onMount(() => {
    queries.set(id, query)
    return () => {
      queries.delete(id)
    }
  })
</script>

{#if query.error}<ErrorToast message={query.error} />{/if}
