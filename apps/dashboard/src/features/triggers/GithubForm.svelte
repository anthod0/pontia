<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import FormShell from './FormShell.svelte'
  import GithubFields from './GithubFields.svelte'
  import { githubKey, type githubReturn } from './github'
  import { useDeviceRuntime } from '../../device/context'
  import Check from 'phosphor-svelte/lib/CheckIcon'
  import { githubSummary, commonInput } from './model'
  import PushPreview from './PushPreview.svelte'
  import type { Trigger, GithubInput } from '../../api/triggers'
  let {
    row,
    origin,
    returned,
  }: { row?: Trigger; origin?: App.PageState['triggerOrigin']; returned?: ReturnType<typeof githubReturn> } =
    $props()
  const restored = untrack(() => returned?.draft)
  const baseline = untrack((): GithubInput => ({
    ...commonInput(row, origin),
    source_kind: 'github',
    source_config: row?.source_kind === 'github' ? row.source_config : { app_id: '', events: [] },
    cooldown_sec: row?.cooldown_sec ?? 0,
  }))
  let draft = $state(structuredClone(restored?.input ?? baseline))
  let custom = $state(restored?.custom ?? untrack(() => !!row))
  const device = useDeviceRuntime()
  let ready = $state(false)
  let leaving = $state(false)
  const valid = $derived(
    ready &&
      draft.source_config.events.length > 0 &&
      Number.isInteger(draft.cooldown_sec) &&
      draft.cooldown_sec >= 0,
  )
  function depart(go: () => void) {
    sessionStorage.setItem(
      githubKey(device.id),
      JSON.stringify({ input: draft, edit: row?.trigger_id, custom, origin }),
    )
    leaving = true
    try {
      go()
    } catch (e) {
      leaving = false
      throw e
    }
  }
</script>

<FormShell
  {row}
  {origin}
  {baseline}
  bind:draft
  bind:custom
  {valid}
  {ready}
  {leaving}
  deliveryStep={3}
  setupTitle={$t('github.setup')}
  fallback={[$t('github.name'), githubSummary(draft.source_config)].filter(Boolean).join(' · ').slice(0, 120)}
  testHint={(target) => $t('hook.test', { target })}
>
  {#snippet children(presetName)}
    <GithubFields
      bind:config={draft.source_config}
      bind:cooldown={draft.cooldown_sec}
      bind:ready
      {depart}
      {returned}
      ondefault={(id) => {
        if (!row && !baseline.source_config.app_id) baseline.source_config.app_id = id
      }}
      onpreset={presetName}
    >
      {#snippet eventsHeading()}
        <div class="mt-3 border-t pt-7 md:-ml-7">
          <h2 class="flex items-center gap-2.5 text-base font-semibold text-heading">
            {#if valid}<Check weight="bold" />{:else}2{/if}{$t('trigger.events')}
          </h2>
        </div>
      {/snippet}
    </GithubFields>
  {/snippet}
  {#snippet preview(target, name)}
    <PushPreview {row} {draft} {target} {name} summary={githubSummary(draft.source_config)} />{/snippet}
</FormShell>
