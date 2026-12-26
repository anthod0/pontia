<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import { page } from '$app/state'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { scheduleList } from '../features/schedules/queries'
  import ScheduleRow from '../features/schedules/ScheduleRow.svelte'
  const schedules = scheduleList()
  const filters = ['all', 'enabled', 'disabled'] as const
  let filter = $state<(typeof filters)[number]>('all')
  const botId = $derived(page.url.searchParams.get('bot'))
  const rows = $derived((schedules.data ?? []).filter(row => !botId || (row.delivery_target_kind === 'bot' && row.delivery_target_id === botId)))
  const selected = $derived(page.url.searchParams.get('id'))
  const detail = $derived(rows.some((s) => s.schedule_id === selected))
  function select(id: string | null) {
    void navigate('/schedules', { id, bot: botId }, { replaceState: !id && !isMobileShell() })
  }
</script>

<section class={detail && !isMobileShell() ? 'mx-auto w-full max-w-[1136px]' : 'mx-auto w-full max-w-4xl py-3 md:py-7'}>
  {#if botId && !page.url.searchParams.has('id')}
    <button class="mb-2 rounded-chip border px-3 py-1 text-xs hover:bg-muted" onclick={()=>navigate('/schedules')}>{$t('bots.title')} · {botId} ×</button>
  {/if}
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
              if (selected) select(null)
            }}
          >
            {$t(`schedule.${item}`)}
          </button>
        {/each}
      </div>
      <small class="hidden text-muted-foreground lg:block">{$t('schedule.hint')}</small>
    </div>
  {/if}
  {#if schedules.error}<ErrorToast message={schedules.error} retry={() => schedules.refetch()} />{/if}
  {#if schedules.isPending}<LoadingRows trailing />
  {:else}
    {#each rows.filter( (s) => (detail ? s.schedule_id === selected : filter === 'all' || s.enabled === (filter === 'enabled')) ) as task (task.schedule_id)}
      <ScheduleRow
        {task}
        expanded={selected === task.schedule_id}
        onexpand={() => select(task.schedule_id)}
      />
    {:else}
      {#if !schedules.error}<p class="py-8 text-center text-sm text-muted-foreground">
          {$t('schedule.empty')}<br />{$t('schedule.hint')}
        </p>{/if}
    {/each}
  {/if}
</section>
