<script lang="ts">
  import { goto } from '$app/navigation'
  import { dashboardPath } from '$lib/dashboardRoutes'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { sourceFor, type Kind } from './catalog'
  import SourceIcon from './SourceIcon.svelte'

  let { kind, note, origin }: { kind: Kind; note?: string; origin: NonNullable<App.PageState['triggerOrigin']> } = $props()
  const source = $derived(sourceFor(kind, $t))
  function open() {
    void goto(dashboardPath('/triggers/new') + '?app=' + source.name, {
      state: { triggerOrigin: origin, mobileBack: isMobileShell() },
    })
  }
</script>

<div class="flex w-full max-w-md items-center gap-3 rounded-panel border bg-card p-3 text-card-foreground">
  <SourceIcon {kind} />
  <div class="grid min-w-0 flex-1 gap-0.5 [overflow-wrap:anywhere]">
    <span class="text-sm font-medium">{source.title}</span>
    <span class="text-xs text-muted-foreground">{note ?? source.hint}</span>
  </div>
  <Button size="sm" aria-label={$t('common.add') + ' ' + source.title} onclick={open}>{$t('common.add')}</Button>
</div>
