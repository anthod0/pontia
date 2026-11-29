<script lang="ts">
  import { page } from '$app/state'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { scheduleList } from '../features/schedules/queries'
  import ScheduleRow from '../features/schedules/ScheduleRow.svelte'
  const schedules = scheduleList()
  const filters = ['all', 'enabled', 'disabled'] as const
  let filter = $state<(typeof filters)[number]>('all')
  const rows = $derived(schedules.data ?? [])
  const enabled = $derived(rows.filter((s) => s.enabled).length)
  const selected = $derived(page.url.searchParams.get('id'))
  const detail = $derived(isMobileShell() && rows.some((s) => s.schedule_id === selected))
  const counts = $derived({ all: rows.length, enabled, disabled: rows.length - enabled })
  function expand(id: string | null) {
    void navigate('/schedules', { id }, { replaceState: !isMobileShell() })
  }
</script>

<section class="mx-auto w-full max-w-4xl py-3 md:py-7">
  {#if !detail}
    <h1 class="hidden text-2xl font-semibold md:block">{$t('schedule.title')}</h1>
    <p class="mt-1 text-sm text-muted-foreground">
      {$t('schedule.intro', { zone: rows[0] ? ' (' + rows[0].device_timezone + ')' : '' })}
    </p>
    <div class="mt-5 flex flex-wrap items-center justify-between gap-x-3 border-b">
      <div class="flex gap-4">
        {#each filters as item}
          <button
            class="border-b-2 py-2 text-sm"
            class:border-transparent={filter !== item}
            class:text-muted-foreground={filter !== item}
            aria-pressed={filter === item}
            onclick={() => {
              filter = item
              if (selected) expand(null)
            }}
          >
            {$t(`schedule.${item}`)} <span class="tabular-nums">{counts[item]}</span>
          </button>
        {/each}
      </div>
      <small class="hidden text-muted-foreground lg:block">{$t('schedule.hint')}</small>
    </div>
  {/if}
  {#if schedules.error}<p role="alert" class="py-2 text-destructive">{schedules.error.message}</p>{/if}
  {#if schedules.isPending}<p class="py-5">{$t('common.loading')}</p>
  {:else}
    {#each rows.filter( (s) => (detail ? s.schedule_id === selected : filter === 'all' || s.enabled === (filter === 'enabled')) ) as task (task.schedule_id)}
      <ScheduleRow
        {task}
        expanded={selected === task.schedule_id}
        onexpand={() => expand(selected === task.schedule_id ? null : task.schedule_id)}
      />
    {:else}
      {#if !schedules.error}<p class="py-8 text-center text-sm text-muted-foreground">
          {$t('schedule.empty')}<br />{$t('schedule.hint')}
        </p>{/if}
    {/each}
  {/if}
</section>
