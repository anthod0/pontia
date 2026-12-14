<script lang="ts">
  import { onMount } from 'svelte'
  import More from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import Transfer from 'phosphor-svelte/lib/ArrowsLeftRightIcon'
  import Trash from 'phosphor-svelte/lib/TrashIcon'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { t } from '$lib/i18n'
  import { useMobileHeader } from '../../shell/mobile/header'
  import type { Schedule } from '../../api/types'
  import { scheduleTitle } from './format'

  let { task, period, compact, ontransfer, ondelete }: {
    task: Schedule
    period: string
    compact: boolean
    ontransfer: () => void
    ondelete: () => void
  } = $props()
  const title = $derived(scheduleTitle(task))
  const header = useMobileHeader()
  const stack = useMobileStack()!
  let open = $state(false)

  onMount(() => {
    header.title.set(heading)
    header.action.set(action)
    return () => {
      header.title.set(null)
      header.action.set(null)
    }
  })
</script>

{#snippet heading()}
  <strong class="mobile-glass flex h-11 min-w-0 items-center gap-2 rounded-chip px-4 font-semibold">
    {#if compact}<span class={['size-1.5 shrink-0 rounded-full', task.enabled ? 'bg-success' : 'bg-muted-foreground']}></span>{/if}
    <span class="truncate">{compact ? title : $t('schedule.title')}</span>
  </strong>
{/snippet}
{#snippet action()}
  <button class="mobile-icon mobile-glass" aria-label={$t('bots.moreActions')} onclick={() => open = true}><More /></button>
{/snippet}

<Sheet.Root bind:open>
  <BottomSheet dismiss={() => open = false} showCloseButton={false}>
    <Sheet.Title class="mt-1 wrap-anywhere">{title}</Sheet.Title>
    <Sheet.Description class="mt-1 mb-2">{task.workflow ? 'Workflow' : 'Session'} · {period}</Sheet.Description>
    {#if task.delivery_target_kind === 'bot'}
      <button class="flex h-12 items-center gap-3 border-b text-base" onclick={() => stack.back(ontransfer)}><Transfer />{$t('schedule.transfer')}…</button>
    {/if}
    <button class="flex h-12 items-center gap-3 text-base text-destructive" onclick={() => stack.back(ondelete)}><Trash />{$t('schedule.delete')}…</button>
  </BottomSheet>
</Sheet.Root>
