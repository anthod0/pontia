<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import Warning from 'phosphor-svelte/lib/WarningCircleIcon'
  import type { DeviceRuntime } from '../../device/runtime'
  import { t } from '$lib/i18n'
  import { triggerList } from './queries'
  import { broken } from './model'
  import { untrack } from 'svelte'
  let {
    device,
    mobile,
    schedule = false,
  }: { device: DeviceRuntime; mobile: boolean; schedule?: boolean } = $props()
  const triggers = untrack(() => schedule)
    ? null
    : triggerList(
        untrack(() => device),
        true,
      )
  const schedules = createQuery(
    () => ({
      queryKey: [device.id, 'schedules', 'list'],
      enabled: schedule,
      queryFn: ({ signal }) => device.api.listSchedules(signal),
    }),
    () => device.queryClient,
  )
  const rows = $derived(schedule ? schedules.data : triggers?.data)
  const n = $derived(schedule ? 0 : triggers?.data?.filter(broken).length)
</script>

{#if n}
  <span class="ml-auto flex items-center gap-1 text-sm text-warning" title={$t('trigger.invalid', { n })}>
    <Warning size={14} />{mobile ? $t('trigger.invalid', { n }) : ''}
  </span>
{:else if mobile && rows}
  <span class="ml-auto text-sm text-muted-foreground">
    {$t('trigger.count', { n: rows.filter((r) => r.enabled).length })}
  </span>
{/if}
