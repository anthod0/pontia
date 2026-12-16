<script lang="ts">
  import { t } from '$lib/i18n'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { Slider } from '$lib/components/ui/slider'
  import { Switch } from '$lib/components/ui/switch'
  import { Input } from '$lib/components/ui/input'
  import Select from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import * as Toggle from '$lib/components/ui/toggle-group'
  import * as Collapsible from '$lib/components/ui/collapsible'
  import Info from 'phosphor-svelte/lib/InfoIcon'
  import Caret from 'phosphor-svelte/lib/CaretDownIcon'
  import type { LoadInput, Snapshot } from '../../api/triggers'
  import { metrics, selected, reading, duration, capacity, rule } from './model'
  import { icons } from './icons'
  let { draft = $bindable(), sample }: { draft: LoadInput; sample?: Snapshot } = $props()
  const c = $derived(draft.source_config)
  const count = $derived(selected(c).length)
  const disk = $derived(sample?.disk)
  const defaults = { cpu_percent: 90, memory_percent: 85, disk_percent: 90 }
  const times = {
    sustain: [0, 30, 60, 180, 300, 600, 1800, 3600],
    cooldown: [0, 300, 900, 1800, 3600, 21600, 86400],
    poll: [5, 15, 30, 60, 300],
  }
  function timeLabel(n: number, key: keyof typeof times) {
    return key === 'cooldown' && !n ? $t('trigger.none') : duration(n, $t)
  }
</script>

{#snippet timing(key: keyof typeof times, n: number, set: (v: number) => void)}
  <div class="grid gap-1.5">
    <span class="font-medium text-heading">{$t(`trigger.${key}`)}</span>
    <Select
      label={$t(`trigger.${key}`)}
      triggerClass="w-full"
      options={times[key]}
      keyOf={String}
      labelOf={(v) => timeLabel(v, key)}
      value={String(n)}
      onValueChange={(v) => set(Number(v))}
    >
      {#snippet trigger()}{timeLabel(n, key)}{/snippet}
      {#snippet option(v)}{timeLabel(v, key)}{/snippet}
    </Select>
    {#if key !== 'poll'}<p class="text-xs text-muted-foreground">{$t(`trigger.${key}Hint`)}</p>{/if}
  </div>
{/snippet}
<div>
  <span class="font-medium text-heading">{$t('trigger.metrics')}</span>
  <small class="text-muted-foreground">{$t('trigger.combine')}</small>
</div>
<div class="divide-y divide-border/70 border-y border-border/70">
  {#each metrics as m}
    {@const Icon = icons[m]}
    {@const v = reading(sample, m, c.disk_path)}
    {@const limit = c[m]}
    <div class="py-2.5">
      <label class="flex min-h-9 items-center gap-2">
        <Checkbox
          checked={limit !== null}
          disabled={limit !== null && count === 1}
          onCheckedChange={(on) => (c[m] = on ? defaults[m] : null)}
        />
        <Icon size={18} />{$t(`trigger.${m}`)}
        <small
          class={[
            'ml-auto',
            limit !== null && v != null && v >= limit ? 'text-warning' : 'text-muted-foreground',
          ]}
        >
          {$t('trigger.current')}
          {v == null ? '—' : Math.round(v) + '%'}
        </small>
      </label>
      {#if limit !== null}
        <div class="flex items-center gap-2 pb-2 text-xs sm:gap-4 pl-[26px]">
          {$t('trigger.atLeast')}
          <div class="relative flex-1">
            <Slider
              type="single"
              aria-label={$t(`trigger.${m}`)}
              class="h-9 [&_[data-slot=slider-range]]:h-full [&_[data-slot=slider-track]]:bg-warning/25"
              min={1}
              max={100}
              value={limit || 1}
              onValueChange={(n) => (c[m] = n)}
            />
            {#if v != null}<span
                class="pointer-events-none absolute bottom-0 h-2 w-0.5 bg-primary"
                style:left={v + '%'}
              ></span>{/if}
          </div>
          <Input
            class="w-[72px]"
            type="number"
            min={1}
            max={100}
            aria-label={$t(`trigger.${m}`) + ' %'}
            value={limit || ''}
            oninput={(e) => (c[m] = e.currentTarget.valueAsNumber || 0)}
          />%
        </div>
        {#if m === 'disk_percent'}
          <div class="flex items-center gap-2 pb-2 text-xs pl-[26px]">
            {$t('trigger.path')}
            <Select
              label={$t('trigger.path')}
              options={sample?.disks ?? []}
              keyOf={(d) => d.path}
              labelOf={(d) => d.path}
              bind:value={c.disk_path}
              triggerClass="min-w-0 flex-1"
            >
              {#snippet trigger()}<span class="truncate">{c.disk_path}</span>{/snippet}
              {#snippet option(d)}{d.path} · {Math.round(d.used_percent)}%{/snippet}
            </Select>
            {#if disk}{capacity(disk.used_bytes, disk.total_bytes)}{/if}
          </div>
        {/if}
      {/if}
    </div>
  {/each}
</div>
{#if count > 1}
  <Toggle.Root
    type="single"
    value={c.match_mode}
    onValueChange={(v) => {
      if (v === 'any' || v === 'all') c.match_mode = v
    }}
    variant="outline"
    spacing={0}
  >
    <Toggle.Item value="any">{$t('trigger.any')}</Toggle.Item><Toggle.Item value="all">
      {$t('trigger.all')}
    </Toggle.Item>
  </Toggle.Root>
{/if}
<div class="grid items-start gap-3 sm:grid-cols-2">
  {@render timing('sustain', c.sustain_sec, (n) => (c.sustain_sec = n))}
  {@render timing('cooldown', draft.cooldown_sec, (n) => (draft.cooldown_sec = n))}
</div>
<Collapsible.Root>
  <Collapsible.Trigger class="flex min-h-10 w-full items-center gap-2">
    <Caret />{$t('trigger.more')}<small class="ml-auto text-muted-foreground">
      {$t('trigger.every', { time: duration(draft.poll_interval_sec, $t) })}{c.notify_on_recovery
        ? ' · ' + $t('trigger.recovery')
        : ''}
    </small>
  </Collapsible.Trigger>
  <Collapsible.Content class="grid gap-3 py-2 sm:grid-cols-2">
    {@render timing('poll', draft.poll_interval_sec, (n) => (draft.poll_interval_sec = n))}
    <div>
      <label class="flex items-center gap-2">
        <Switch bind:checked={c.notify_on_recovery} />{$t('trigger.recovery')}
      </label><small class="text-muted-foreground">{$t('trigger.recoverHint')}</small>
    </div>
  </Collapsible.Content>
</Collapsible.Root>
<p class="flex gap-2 text-13">
  <Info class="mt-0.5 shrink-0 text-primary" /><span>
    {$t(c.sustain_sec ? 'trigger.summary' : 'trigger.instant', {
      rule: rule(c, $t),
      time: duration(c.sustain_sec, $t),
    })}
    {draft.cooldown_sec ? $t('trigger.quiet', { time: duration(draft.cooldown_sec, $t) }) : ''}
  </span>
</p>
