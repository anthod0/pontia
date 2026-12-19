<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import { Input } from '$lib/components/ui/input'
  import FormShell from './FormShell.svelte'
  import { commonInput, duration } from './model'
  import type { Trigger, RssInput } from '../../api/triggers'

  let { row, origin }: { row?: Trigger; origin?: App.PageState['triggerOrigin'] } = $props()
  const baseline = untrack((): RssInput => ({
    ...commonInput(row, origin),
    source_kind: 'rss',
    source_config: row?.source_kind === 'rss' ? row.source_config : { url: '', keyword: null },
    poll_interval_sec: row?.poll_interval_sec ?? 900,
    cooldown_sec: row?.cooldown_sec ?? 0,
  }))
  let draft = $state(structuredClone(baseline))
  let custom = $state(untrack(() => !!row))
  const valid = $derived(
    /^https?:\/\//i.test(draft.source_config.url) && URL.canParse(draft.source_config.url) &&
      Number.isInteger(draft.poll_interval_sec) &&
      draft.poll_interval_sec >= 300 && draft.poll_interval_sec <= 86400 &&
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
  setupTitle={$t('trigger.feed')}
  fallback={$t('trigger.feed')}
  testHint={(target) => $t('trigger.pathTest', { target })}
>
  {#snippet children()}
    <p class="text-muted-foreground">{$t('trigger.feedHint')}</p>
    <label class="grid gap-1.5">
      {$t('trigger.feedUrl')}
      <Input type="url" placeholder="https://example.org/feed" bind:value={draft.source_config.url} />
    </label>
    <label class="grid gap-1.5">
      {$t('trigger.feedKeyword')}
      <Input bind:value={draft.source_config.keyword} />
    </label>
    <label class="grid gap-1.5">
      {$t('trigger.feedInterval')}
      <Input type="number" min="300" max="86400" bind:value={draft.poll_interval_sec} />
    </label>
    <label class="grid gap-1.5">
      {$t('trigger.cooldownSeconds')}
      <Input type="number" min="0" max="86400" bind:value={draft.cooldown_sec} />
    </label>
  {/snippet}
  {#snippet preview(target, name)}
    <p class="wrap-anywhere">{name} · {draft.source_config.url} → {target}</p>
    <p>{$t('trigger.every', { time: duration(draft.poll_interval_sec, $t) })}</p>
  {/snippet}
</FormShell>
