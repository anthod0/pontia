<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { createInfiniteQuery, createMutation } from '@tanstack/svelte-query'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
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
  const chats = $derived([
    { id: '', title: $t('schedule.mainChat') },
    ...(topics.data?.pages.flatMap(page => page.topics) ?? []),
  ])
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
    <div class="grid min-w-0 gap-1.5">
      Bot
      <ResponsiveSelect label="Bot" triggerClass="w-full" bind:value={bot} onValueChange={() => topic = ''}
        options={bots.data ?? []} keyOf={item => item.bot_id} labelOf={item => item.name}
        loading={bots.isLoading} disabled={transfer.isPending}>
        {#snippet trigger()}<span class="truncate">{bots.data?.find(item => item.bot_id === bot)?.name ?? $t('schedule.chooseBot')}</span>{/snippet}
        {#snippet option(item)}<span class="truncate">{item.name}</span>{/snippet}
      </ResponsiveSelect>
    </div>
    <div class="grid min-w-0 gap-1.5">
      {$t('schedule.chat')}
      <ResponsiveSelect label={$t('schedule.chat')} triggerClass="w-full" bind:value={topic}
        options={chats} keyOf={item => item.id} labelOf={item => item.title} disabled={!bot || transfer.isPending}>
        {#snippet trigger()}<span class="truncate">{chats.find(item => item.id === topic)?.title}</span>{/snippet}
        {#snippet option(item)}<span class="truncate">{item.title}</span>{/snippet}
      </ResponsiveSelect>
    </div>
    {#if topics.hasNextPage}
      <Button variant="outline" disabled={topics.isFetchingNextPage} onclick={() => topics.fetchNextPage()}>{$t('common.loadMore')}</Button>
    {/if}
    {#if error}<ErrorToast message={error} retry={bots.error ? () => bots.refetch() : topics.error ? () => topics.refetch() : undefined} />{/if}
    <Dialog.Footer>
      <Button variant="outline" onclick={onclose}>{$t('common.cancel')}</Button>
      <Button disabled={!bot || transfer.isPending || (bot === task.delivery_target_id && (topic || null) === task.delivery_topic_id)} onclick={() => transfer.mutate()}>{$t('schedule.transfer')}</Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
