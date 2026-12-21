<script lang="ts">
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { dashboardPath } from '$lib/navigation'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import type { BotTriggerEvent } from '../../api/types'
  import SourceIcon from '../../features/triggers/SourceIcon.svelte'
  import { date, metrics, reading } from '../../features/triggers/model'

  let { events, mobile = false }: { events: BotTriggerEvent[]; mobile?: boolean } = $props()
  let expanded = $state(false)
  let toggle = $state<HTMLButtonElement>()
  const latest = $derived(events[events.length - 1])
  const single = $derived(events.length === 1)
  const same = $derived(single || (latest.trigger_id && events.every(e => e.trigger_id === latest.trigger_id)))
  const sources = $derived([...new Set(events.map(e => e.source_kind))])
  const failed = (e: BotTriggerEvent) => e.delivery_status === 'permanent_failure' || e.delivery_status === 'retryable_failure' || e.delivery_status === 'target_unavailable'
</script>

{#snippet icon(kind: BotTriggerEvent['source_kind'])}
  <span class="flex size-4 shrink-0 items-center justify-center [&>*]:size-4"><SourceIcon {kind} small /></span>
{/snippet}

{#snippet badge(kind: BotTriggerEvent['event_kind'])}
  <span class={['shrink-0', kind === 'recovered' && 'text-success', kind === 'test' && 'rounded-item bg-muted px-1 text-primary']}>{$t(`trigger.event.${kind}`)}</span>
{/snippet}

<div class="flex min-w-0 flex-col items-center gap-2 text-xs text-muted-foreground">
  <button bind:this={toggle} type="button" aria-expanded={expanded} onclick={() => expanded = !expanded}
    class={['group flex max-w-full items-center gap-1.5 whitespace-nowrap rounded-action focus-visible:ring-2 focus-visible:ring-ring', mobile && 'min-h-11']}>
    {#each sources.slice(0, mobile ? 1 : 3) as source}{@render icon(source)}{/each}
    {#if same}<span class="max-w-[40%] truncate font-medium text-foreground">{latest.trigger_name}</span>·{/if}
    {#if latest.event_kind !== 'fired'}{@render badge(latest.event_kind)}{/if}
    <span class="truncate">{single ? latest.summary : $t(same ? 'bots.triggerCount' : 'bots.triggerEvents', { n: events.length })}</span>
    {#if events.some(failed)}<span class="text-destructive">{$t('bots.triggerFailed')}</span>{/if}
    · <time>{date(latest.created_at, $currentLocale, true)}</time>
    <span class={buttonVariants({ variant: 'ghost', size: 'xs', class: 'text-primary group-hover:bg-muted group-aria-expanded:bg-muted' })}>
      {#if expanded}{$t('bots.hideExchange')}<CaretUpIcon class="size-3" />
      {:else}{$t('failure.details')}<CaretDownIcon class="size-3" />{/if}
    </span>
  </button>
  {#if expanded}
    <div class="w-full space-y-3 rounded-panel bg-muted/50 px-4 py-3 sm:max-w-[84%]">
      {#each events as event (event.id)}
        {@const payload = event.payload}
        {@const sample = payload.sample}
        <article class="space-y-1.5 [overflow-wrap:anywhere]">
          <header class="flex flex-wrap items-center gap-x-2 gap-y-1">
            {@render icon(event.source_kind)}
            <strong class="font-medium text-foreground">{event.trigger_name}</strong>
            {@render badge(event.event_kind)}
            <time>{new Date(event.created_at).toLocaleString($currentLocale)}</time>
            {#if event.trigger_id}
              <a class="ml-auto text-primary hover:underline" href={dashboardPath('/triggers') + '?id=' + encodeURIComponent(event.trigger_id)}>{$t('bots.triggerView')} ↗</a>
            {/if}
          </header>
          <div class="space-y-1 whitespace-pre-wrap text-13 leading-relaxed text-foreground/80 sm:pl-6">
            <p>{event.summary}</p>
            {#if payload.text && payload.text !== event.summary}
              <p>{payload.text}</p>
            {:else if sample}
              <div class="flex flex-wrap gap-x-4">
                {#each metrics as metric}
                  {#if metric !== 'disk_percent' || sample.disk}
                    <span>{$t(`trigger.${metric}`)} <b class="font-medium">{reading(sample, metric, sample.disk?.path ?? '/')?.toFixed(1)}%</b></span>
                  {/if}
                {/each}
              </div>
            {:else if payload.entries}
              {#each payload.entries as entry}<p>• {entry}</p>{/each}
            {:else if payload.changes}
              <p>{payload.path}</p>
              {#each payload.changes as change}<p>{change.change} · {change.name}</p>{/each}
            {/if}
            {#if event.note}<p class="text-muted-foreground">{$t('trigger.note')} · {event.note}</p>{/if}
            {#if failed(event) || event.delivery_error}<p class="text-destructive">{failed(event) ? $t('bots.triggerFailed') : $t('trigger.delivery.uncertain')} {event.delivery_error ?? ''}</p>{/if}
          </div>
        </article>
      {/each}
      <footer class="flex justify-center">
        <Button variant="ghost" size="xs" onclick={() => { expanded = false; toggle?.focus() }}>{$t('bots.hideExchange')}<CaretUpIcon class="size-3" /></Button>
      </footer>
    </div>
  {/if}
</div>
