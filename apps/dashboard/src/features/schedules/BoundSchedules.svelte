<script lang="ts">
  import { navigate } from '$lib/navigation'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import Clock from 'phosphor-svelte/lib/ClockCountdownIcon'
  import { t, currentLocale } from '$lib/i18n'
  import * as Popover from '$lib/components/ui/popover'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { scheduleList } from './queries'
  import { cadence } from './format'
  import BoundTask from './BoundTask.svelte'
  let { sessionId, mobile = false }: { sessionId: string; mobile?: boolean } = $props()
  const schedules = scheduleList()
  const tasks = $derived(
    schedules.data?.filter(
      (s) => s.delivery_target_kind === 'session' && s.delivery_target_id === sessionId,
    ) ?? [],
  )
  const stack = useMobileStack()
  let open = $state(false)
  function manage(id: string) {
    const go = () => void navigate('/schedules', { id })
    if (mobile && stack) stack.back(go)
    else {
      open = false
      go()
    }
  }
</script>

{#snippet label()}<Clock class="size-3.5 shrink-0 text-primary" /><span class="truncate">
    {tasks.length === 1
      ? cadence(tasks[0].cron_expr, $currentLocale, $t)
      : $t('schedule.count', { n: tasks.length })}
  </span>{/snippet}
{#snippet list()}<div class="max-h-[60dvh] overflow-y-auto">
    {#each tasks as task (task.schedule_id)}<BoundTask
        {task}
        manage={() => manage(task.schedule_id)}
      />{/each}
  </div>{/snippet}
{#if tasks.length}
  {#if mobile}
    <Sheet.Root bind:open>
      <Sheet.Trigger
        class="flex max-w-[42%] shrink-0 items-center gap-1 border-r pr-2 text-xs text-muted-foreground"
      >
        {@render label()}
      </Sheet.Trigger>
      <BottomSheet dismiss={() => (open = false)} aria-describedby={undefined}>
        <Sheet.Title class="mb-2">{$t('schedule.bound')}</Sheet.Title>{@render list()}
      </BottomSheet>
    </Sheet.Root>
  {:else}
    <Popover.Root bind:open>
      <Popover.Trigger
        class="flex max-w-[45%] items-center gap-1 rounded-item px-2 font-mono text-xs text-muted-foreground hover:bg-muted"
      >
        {@render label()}
      </Popover.Trigger>
      <Popover.Content
        side="top"
        align="end"
        role="dialog"
        aria-label={$t('schedule.bound')}
        class="w-[340px]"
      >
        <h2 class="mb-1 text-xs text-muted-foreground">{$t('schedule.bound')}</h2>
        {@render list()}
      </Popover.Content>
    </Popover.Root>
  {/if}
{/if}
