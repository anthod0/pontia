<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import Clock from 'phosphor-svelte/lib/ClockCountdownIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { scheduleTitle, slot } from './format'
  import { scheduleDetail } from './queries'
  let { id, scheduledFor, zone }: { id: string; scheduledFor: string; zone: string } = $props()
  const query = scheduleDetail(() => id)
</script>

<div
  class="mx-auto flex w-full max-w-[760px] flex-wrap items-center gap-x-2 gap-y-1 border-b py-2 text-13 text-muted-foreground"
>
  <Clock class="size-4" /><span>
    {$t('schedule.source')} · {$t('schedule.planned')}
    {slot(scheduledFor, zone, $currentLocale)}
  </span>
  <code class="break-all text-xs">{id}</code>
  {#if query.data}<span class="min-w-0 truncate text-foreground">{scheduleTitle(query.data)}</span>
    <button class="text-primary md:ml-auto" onclick={() => navigate('/schedules', { id })}>
      {$t('schedule.manage')}
    </button>
  {:else if query.data === null}<span>{$t('schedule.removed')}</span>{/if}
  {#if query.error}<ErrorToast message={query.error.message} retry={() => query.refetch()} />{/if}
</div>
