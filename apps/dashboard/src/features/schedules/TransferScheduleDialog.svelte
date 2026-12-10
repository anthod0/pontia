<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { createInfiniteQuery, createMutation } from '@tanstack/svelte-query'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import { t } from '$lib/i18n'
  import type { Schedule } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { createBotList } from '../bots/botDirectory.svelte'
  import { topicListOptions } from '../bots/botTopicDetail.svelte'
  import { scheduleTitle } from './format'

  let { task, onclose }: { task: Schedule; onclose: () => void } = $props()
  const device = useDeviceRuntime()
  const bots = createBotList(device)
  let bot = $state('')
  let topic = $state('')
  const topics = createInfiniteQuery(
    () => ({ ...topicListOptions(device, bot, 'open'), enabled: !!bot }),
    () => device.queryClient,
  )
  const transfer = createMutation(
    () => ({
      mutationFn: () => device.api.transferSchedule(task.schedule_id, bot, topic || null),
      onSuccess: async () => {
        await device.queryClient.invalidateQueries({ queryKey: [device.id, 'schedules'] })
        onclose()
      },
    }),
    () => device.queryClient,
  )
  const error = $derived(transfer.error ?? bots.error ?? topics.error)
</script>

<Dialog.Root open onOpenChange={(open) => { if (!open) onclose() }}>
  <Dialog.Content>
    <Dialog.Header>
      <Dialog.Title>{$t('schedule.transfer')}</Dialog.Title>
      <Dialog.Description>{scheduleTitle(task)}</Dialog.Description>
    </Dialog.Header>
    <label class="grid gap-1.5 text-sm">
      Bot
      <select class="w-full rounded-item border bg-background p-2" bind:value={bot} onchange={() => (topic = '')} disabled={transfer.isPending}>
        <option value="" disabled>{$t('schedule.chooseBot')}</option>
        {#each bots.data ?? [] as item (item.bot_id)}
          <option value={item.bot_id}>{item.name}</option>
        {/each}
      </select>
    </label>
    <label class="grid gap-1.5 text-sm">
      {$t('schedule.chat')}
      <select class="w-full rounded-item border bg-background p-2" bind:value={topic} disabled={!bot || transfer.isPending}>
        <option value="">{$t('schedule.mainChat')}</option>
        {#each topics.data?.pages ?? [] as page}
          {#each page.topics as item (item.id)}
            <option value={item.id}>{item.title}</option>
          {/each}
        {/each}
      </select>
    </label>
    {#if topics.hasNextPage}
      <Button variant="outline" disabled={topics.isFetchingNextPage} onclick={() => topics.fetchNextPage()}>{$t('common.loadMore')}</Button>
    {/if}
    {#if error}<ErrorToast message={error.message} retry={bots.error ? () => bots.refetch() : topics.error ? () => topics.refetch() : undefined} />{/if}
    <Dialog.Footer>
      <Button variant="outline" onclick={onclose}>{$t('common.cancel')}</Button>
      <Button disabled={!bot || transfer.isPending || (bot === task.delivery_target_id && (topic || null) === task.delivery_topic_id)} onclick={() => transfer.mutate()}>{$t('schedule.transfer')}</Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
