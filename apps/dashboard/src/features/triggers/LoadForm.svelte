<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import FormShell from './FormShell.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { Button } from '$lib/components/ui/button'
  import Lightning from 'phosphor-svelte/lib/LightningIcon'
  import { useDeviceRuntime } from '../../device/context'
  import Conditions from './Conditions.svelte'
  import { initialInput, metrics, presets, duration, rule, selected, matches, reading } from './model'
  import type { Trigger } from '../../api/triggers'
  let { row, origin }: { row?: Trigger; origin?: App.PageState['triggerOrigin'] } = $props()
  const baseline = untrack(() => initialInput(row, origin))
  let draft = $state(structuredClone(baseline))
  let custom = $state(untrack(() => !!row))
  const device = useDeviceRuntime()
  const c = $derived(draft.source_config)
  function applyLoadPreset(preset: (typeof presets)[number]) {
    for (const metric of metrics) c[metric] = metric === preset.metric ? preset.threshold : null
    c.sustain_sec = preset.sustain
    draft.cooldown_sec = preset.cooldown
  }
  const valid = $derived(selected(c).length > 0 && selected(c).every((m) => c[m]! >= 1 && c[m]! <= 100))
  const snapshot = createQuery(
    () => ({
      queryKey: [device.id, 'load', c.disk_path],
      queryFn: ({ signal }) => device.api.loadSnapshot(c.disk_path, signal),
      refetchInterval: draft.poll_interval_sec * 1000,
    }),
    () => device.queryClient,
  )
  const sample = $derived(snapshot.data)
  const matched = $derived(sample && matches(c, sample))
</script>

<FormShell
  {row}
  {origin}
  {baseline}
  bind:draft
  bind:custom
  {valid}
  setupTitle={$t('trigger.condition')}
  fallback={rule(c, $t) + ' · ' + duration(c.sustain_sec, $t)}
  nameHint={$t('trigger.nameHint')}
  example={$t('trigger.example')}
  sourceError={snapshot.error}
  testHint={(target) => $t('trigger.testHint', { target })}
>
  {#snippet children(presetName)}
    {#if !row}
      <fieldset>
        <legend class="mb-2 font-medium text-heading">{$t('trigger.presets')}</legend>
        <div class="flex flex-wrap gap-2">
          {#each presets as preset}
            <Button
              size="sm"
              variant="outline"
              onclick={() => {
                applyLoadPreset(preset)
                presetName($t(`trigger.${preset.name}`))
              }}
            >
              {$t(`trigger.${preset.name}`)}
            </Button>
          {/each}
        </div>
      </fieldset>
    {/if}
    <Conditions bind:draft {sample} />{/snippet}
  {#snippet preview(target, name)}
    <div class="grid gap-3">
      <h2 class="font-semibold">{$t('trigger.live')}</h2>
      <div class={['rounded-item p-3', matched ? 'bg-warning/10 text-warning-foreground' : 'bg-muted']}>
        {#if sample}<strong>{$t(matched ? 'trigger.yes' : 'trigger.no')}</strong>
          <p>
            {selected(c)
              .map((m) => $t(`trigger.${m}`) + ' ' + Math.round(reading(sample, m, c.disk_path) ?? 0) + '%')
              .join(' · ')}{matched ? ' · ' + duration(c.sustain_sec, $t) : ''}
          </p>{:else}—{/if}
      </div>
      <h3 class="font-medium">{$t('trigger.sample')}</h3>
      <div class="border-l-2 pl-3">
        <div class="flex items-center gap-1 text-muted-foreground text-xs">
          <Lightning />{$t('trigger.title')} → {target || '—'}
        </div>
        <div class="space-y-1 pt-2">
          <strong>{name}</strong>
          <p>{rule(c, $t)}</p>
          <p>{sample?.hostname} · {duration(c.sustain_sec, $t)}</p>
          <p class="whitespace-pre-wrap">{draft.action_config.note}</p>
        </div>
      </div>
      <small class="text-muted-foreground">{$t('trigger.sampleHint')}</small>
    </div>
  {/snippet}
</FormShell>
