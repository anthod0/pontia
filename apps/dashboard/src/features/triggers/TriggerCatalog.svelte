<script lang="ts">
  import { t } from '$lib/i18n'
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { dashboardPath } from '$lib/navigation'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import CatalogGrid from '$lib/components/catalog/CatalogGrid.svelte'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import Shield from 'phosphor-svelte/lib/ShieldCheckIcon'
  import SourceIcon from './SourceIcon.svelte'
  import { sources, sourceFor } from './catalog'
  import type { Trigger } from '../../api/triggers'
  let { rows, connected, creating }: { rows: Trigger[]; connected: boolean; creating: boolean } = $props()
  const cards = $derived(sources.map((s) => sourceFor(s.kind, $t)))
  const categories = [...new Set(sources.map((s) => s.category).filter((c) => c !== null))]
  const filters = $derived([
    { value: 'all', label: $t('schedule.all') },
    ...categories.map((value) => ({ value, label: $t(`trigger.${value}`) })),
  ])
  const open = (app: string) => goto(dashboardPath('/triggers/new') + '?' + new URLSearchParams({ app }), {
    state: { triggerOrigin: page.state.triggerOrigin, mobileBack: isMobileShell() },
  })
</script>

<CatalogGrid
  {cards}
  {filters}
  focus={creating}
  title={$t(creating || !rows.length ? 'trigger.chooseSource' : 'trigger.add')}
  copy={{
    search: $t('trigger.searchSources'),
    pagination: $t('trigger.pagination'),
    previous: $t('trigger.previous'),
    next: $t('trigger.next'),
  }}
  fields={(s) => [s.title, s.hint, s.method, s.keywords, s.category ? $t(`trigger.${s.category}`) : '']}
>
  {#snippet card(s)}
    {@const count = rows.filter((r) => r.source_kind === s.kind).length}
    {@const linked = s.kind === 'github' && connected}
    <div
      class={[
        'relative grid grid-cols-[auto_minmax(0,1fr)_auto] grid-rows-[auto_1fr] items-center gap-2 rounded-panel border bg-card p-3 hover:border-primary/60',
        !s.category && 'border-dashed',
      ]}
    >
      <SourceIcon kind={s.kind} />
      <div class="grid min-w-0 flex-1 gap-1">
        <span class="font-medium">{s.title}</span>
        {#if count || linked}<Badge variant="secondary">
            {linked ? $t('mcp.presetConnected') + ' · ' : ''}{$t(
              count === 1 ? 'trigger.one' : 'trigger.count',
              { n: count },
            )}
          </Badge>
        {:else}<span class="truncate text-xs text-muted-foreground" title={s.method}>{s.method}</span>{/if}
      </div>
      <Button
        size="sm"
        variant="outline"
        class="after:absolute after:inset-0"
        aria-label={$t('common.add') + ' ' + s.title}
        onclick={() => open(s.name)}
      >
        {$t('common.add')}
      </Button>
      <span class="col-span-full self-start text-xs text-muted-foreground">{s.hint}</span>
    </div>
  {/snippet}
  {#snippet empty(query)}
    <div class="col-span-full space-y-3 py-6 text-center">
      <p role="status" class="wrap-anywhere text-muted-foreground">{$t('trigger.noSources', { query })}</p>
      <Button variant="outline" onclick={() => open('webhook')}>{$t('trigger.useWebhook')}</Button>
    </div>
  {/snippet}
</CatalogGrid>
<p class="mt-5 flex items-start gap-2 text-xs text-muted-foreground">
  <Shield size={16} class="shrink-0" />{$t('trigger.privacy')}
</p>
