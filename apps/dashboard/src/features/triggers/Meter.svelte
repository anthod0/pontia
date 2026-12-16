<script lang="ts">
  import { t } from '$lib/i18n'
  import { Progress } from '$lib/components/ui/progress'
  import type { Sample } from '../../api/triggers'
  import { icons } from './icons'
  import { reading, capacity, type Metric } from './model'
  let {
    metric,
    sample,
    path = '/',
    limit,
    large = false,
    disabled = false,
    compact = false,
  }: {
    metric: Metric
    sample?: Sample | null
    path?: string
    limit?: number | null
    large?: boolean
    disabled?: boolean
    compact?: boolean
  } = $props()
  const Icon = $derived(icons[metric])
  const value = $derived(reading(sample, metric, path))
  const warning = $derived(!disabled && value != null && value >= (limit ?? 85))
</script>

<div
  class={[
    'min-w-0 tabular-nums',
    large ? 'space-y-2 text-sm md:not-first:border-l md:border-border/70 md:not-first:pl-5' : 'text-xs',
    compact && 'md:w-24',
  ]}
>
  <div class="flex items-center gap-1">
    {#if large}<Icon size={18} />{/if}
    <span class="truncate">{$t(`trigger.${metric}`)}{metric === 'disk_percent' ? ' ' + path : ''}</span>
    {#if !large}<strong class={['ml-auto', warning && 'text-warning-foreground']}>
        {value == null ? '—' : Math.round(value) + '%'}
      </strong>{/if}
  </div>
  {#if large}
    <div class="text-xs text-muted-foreground">
      {!sample
        ? '—'
        : metric === 'cpu_percent'
          ? $t('trigger.cores', { n: sample.cpu_cores, load: sample.load_avg[0].toFixed(1) })
          : metric === 'memory_percent'
            ? capacity(sample.memory_used_bytes, sample.memory_total_bytes)
            : sample.disk
              ? capacity(sample.disk.used_bytes, sample.disk.total_bytes)
              : '—'}
    </div>
    <strong class={['block text-[28px]', warning && 'text-warning-foreground']}>
      {value == null ? '—' : Math.round(value) + '%'}
    </strong>
  {/if}
  <div class="relative mt-1">
    <Progress
      value={value ?? 0}
      class={[
        large ? 'h-2.5' : 'h-1.5',
        disabled ? '[&>div]:bg-muted-foreground' : warning && '[&>div]:bg-warning',
      ]}
    />
    {#if limit}<span class="absolute -inset-y-0.5 w-0.5 bg-heading" style:left={limit + '%'}></span>{/if}
  </div>
  {#if large}<small class="text-muted-foreground">{$t('trigger.threshold')} {limit}%</small>{/if}
</div>
