<script lang="ts">
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { t, currentLocale } from '$lib/i18n'
  import { dashboardPath } from '$lib/navigation'
  import { Button } from '$lib/components/ui/button'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import FailureNotice from '$lib/components/FailureNotice.svelte'
  import Arrow from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import { useDeviceRuntime } from '../../device/context'
  import type { Trigger } from '../../api/triggers'
  import { date, chatPath, metrics, reading } from './model'
  let { row, highlight }: { row: Trigger; highlight?: string } = $props()
  const device = useDeviceRuntime()
  const events = createInfiniteQuery(
    () => ({
      queryKey: [device.id, 'triggers', row.trigger_id, 'events'],
      initialPageParam: null as string | null,
      queryFn: ({ pageParam, signal }) => device.api.triggerEvents(row.trigger_id, pageParam, signal),
      getNextPageParam: (p) => p.meta.next_before,
      refetchInterval: (row.poll_interval_sec ?? 15) * 1000,
    }),
    () => device.queryClient,
  )
  const load = $derived(row.source_kind === 'system_load')
  const columns = $derived(
    !load
      ? (['time', 'event', 'result', 'details'] as const)
      : (['time', 'event', 'reading', 'result', 'details'] as const),
  )
  const layout = $derived(
    !load ? 'md:grid-cols-[1.2fr_.8fr_1fr_2fr_2rem]' : 'md:grid-cols-[1.2fr_.8fr_1.6fr_1fr_2fr_2rem]',
  )
</script>

<div class="flex flex-wrap items-center justify-between gap-2">
  <h2 class="text-base font-semibold">{$t('trigger.history')}</h2>
  {#if load}<small class="text-muted-foreground">{$t('trigger.historyNote')}</small>{/if}
</div>
<div class="mt-3 divide-y divide-border/70 text-13">
  <div class={['hidden gap-x-3 py-2 text-muted-foreground md:grid', layout]}>
    {#each columns as k}<span>{$t(`trigger.${k}`)}</span>{/each}
  </div>
  {#each events.data?.pages.flatMap((p) => p.data) ?? [] as event (event.event_id)}
    {@const sample = event.payload.sample}
    {@const readings = sample
      ? metrics
          .filter((m) => m !== 'disk_percent' || sample.disk)
          .map(
            (m) => $t(`trigger.${m}`) + ' ' + Math.round(reading(sample, m, sample.disk?.path ?? '/')!) + '%',
          )
          .join(' · ')
      : ''}
    {@const status = event.delivery_status}
    {@const kind = event.event_kind}
    <div
      class={[
        'grid grid-cols-[auto_1fr_auto] items-center gap-x-3 gap-y-1 py-3',
        layout,
        (highlight === event.event_id || (kind === 'test' && event === events.data?.pages[0].data[0])) &&
          'rounded-item bg-selected',
      ]}
    >
      <time>{date(event.occurred_at, $currentLocale)}</time>
      <span
        class={[
          'font-medium',
          kind === 'fired'
            ? 'text-warning-foreground'
            : kind === 'recovered'
              ? 'text-success'
              : kind === 'test'
                ? 'text-primary'
                : 'text-muted-foreground',
        ]}
      >
        {$t(`trigger.event.${kind}`)}
      </span>
      {#if load}<span class="max-md:hidden">
          {readings || '—'}
        </span>{/if}
      <div class="flex flex-wrap items-center gap-1 max-md:col-span-2 max-md:row-start-2 md:contents">
        <span
          class={[
            status === 'delivered'
              ? 'text-success'
              : status === 'retryable_failure'
                ? 'text-destructive'
                : status === 'permanent_failure'
                  ? 'text-warning'
                  : 'text-muted-foreground',
          ]}
        >
          ● {$t(`trigger.delivery.${status}`)}{event.occurrence_count > 1
            ? ' ×' + event.occurrence_count
            : ''}
        </span>
        <span class="wrap-anywhere text-muted-foreground">
          <span class="md:hidden">· {load && readings ? readings + ' · ' : ''}</span>
          {kind === 'suppressed' && event.payload.cooldown_until
            ? $t('trigger.cooling', { time: date(event.payload.cooldown_until, $currentLocale, true) })
            : event.summary}
        </span>
      </div>
      {#if status === 'delivered'}<a
          aria-label={$t('trigger.open')}
          class="grid size-8 place-items-center text-primary max-md:col-start-3 max-md:row-span-2 max-md:row-start-1 max-md:size-11"
          href={dashboardPath(chatPath(event))}
        >
          <Arrow />
        </a>{/if}
      {#if event.delivery_error}<div class="col-span-full text-xs text-destructive">
          <FailureNotice failure={{ category: 'unknown', summary: event.delivery_error, retryable: false }} />
        </div>{/if}
    </div>
  {:else}{#if events.data}<p class="py-4 text-muted-foreground">{$t('trigger.never')}</p>{/if}{/each}
</div>
{#if events.error}<ErrorToast message={events.error} retry={() => events.refetch()} />{/if}
{#if events.hasNextPage}<Button
    size="sm"
    variant="outline"
    disabled={events.isFetchingNextPage}
    onclick={() => events.fetchNextPage()}
  >
    {$t('trigger.older')}
  </Button>{/if}
