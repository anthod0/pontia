<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import { Input } from '$lib/components/ui/input'
  import FormShell from './FormShell.svelte'
  import { commonInput, duration } from './model'
  import type { Trigger, PathWatchInput } from '../../api/triggers'

  let { row, origin }: { row?: Trigger; origin?: App.PageState['triggerOrigin'] } = $props()
  const baseline = untrack((): PathWatchInput => ({
    ...commonInput(row, origin),
    source_kind: 'path_watch',
    source_config: row?.source_kind === 'path_watch' ? row.source_config : { path: '', filename: null, extension: null },
    poll_interval_sec: row?.poll_interval_sec ?? 15,
    cooldown_sec: row?.cooldown_sec ?? 0,
  }))
  let draft = $state(structuredClone(baseline))
  let custom = $state(untrack(() => !!row))
  const valid = $derived(
    draft.source_config.path.startsWith('/') &&
      !draft.source_config.filename?.includes('/') &&
      (!draft.source_config.extension || /^\.?[^./]+$/.test(draft.source_config.extension)) &&
      Number.isInteger(draft.poll_interval_sec) &&
      draft.poll_interval_sec >= 5 && draft.poll_interval_sec <= 3600 &&
      Number.isInteger(draft.cooldown_sec) &&
      draft.cooldown_sec >= 0 && draft.cooldown_sec <= 86400,
  )
</script>

<FormShell
  {row}
  {origin}
  {baseline}
  bind:draft
  bind:custom
  {valid}
  setupTitle={$t('trigger.pathWatch')}
  fallback={$t('trigger.pathWatch')}
  testHint={(target) => $t('trigger.pathTest', { target })}
>
  {#snippet children()}
    <p class="text-muted-foreground">{$t('trigger.pathHint')}</p>
    <label class="grid gap-1.5">
      {$t('trigger.absolutePath')}
      <Input placeholder="/srv/reports" bind:value={draft.source_config.path} />
    </label>
    <label class="grid gap-1.5">
      {$t('trigger.filename')}
      <Input placeholder="report.csv" bind:value={draft.source_config.filename} />
    </label>
    <label class="grid gap-1.5">
      {$t('trigger.extension')}
      <Input placeholder="csv" bind:value={draft.source_config.extension} />
    </label>
    <label class="grid gap-1.5">
      {$t('trigger.pathInterval')}
      <Input type="number" min="5" max="3600" bind:value={draft.poll_interval_sec} />
    </label>
    <label class="grid gap-1.5">
      {$t('trigger.cooldownSeconds')}
      <Input type="number" min="0" max="86400" bind:value={draft.cooldown_sec} />
    </label>
  {/snippet}
  {#snippet preview(target, name)}
    <p class="wrap-anywhere">{name} · {draft.source_config.path} → {target}</p>
    <p>{$t('trigger.every', { time: duration(draft.poll_interval_sec, $t) })}</p>
  {/snippet}
</FormShell>
