<script lang="ts">
  import { t } from '$lib/i18n'
  import ThoughtPlanEntries from './ThoughtPlanEntries.svelte'
  import CircleIcon from 'phosphor-svelte/lib/CircleIcon'
  import type { ManagedPlanEntry } from '../../../api/types'

  let { entries, connected = false }: { entries: ManagedPlanEntry[]; connected?: boolean } = $props()
</script>

<div class="relative flex min-w-0 gap-3 py-1.5">
  <span class="flex size-6 shrink-0 items-center justify-center text-muted-foreground">
    <CircleIcon class="size-4" aria-hidden="true" />
  </span>
  {#if connected}
    <span class="absolute -bottom-2.5 left-[0.71875rem] top-7.5 w-px bg-border" aria-hidden="true"></span>
  {/if}
  <div class="min-w-0 flex-1 pt-0.5 text-sm leading-5">
    <div class="font-medium text-foreground/75">{$t('chat.plan')}</div>
    <ThoughtPlanEntries {entries} />
  </div>
</div>
