<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import SetupGuide from './SetupGuide.svelte'
  import FormShell from './FormShell.svelte'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import SecretFields from './SecretFields.svelte'
  import PushPreview from './PushPreview.svelte'
  import { commonInput } from './model'
  import type { Trigger, XStreamInput } from '../../api/triggers'
  let { row, origin }: { row?: Trigger; origin?: App.PageState['triggerOrigin'] } = $props()
  const baseline = untrack((): XStreamInput => ({
    ...commonInput(row, origin),
    source_kind: 'x_stream',
    source_config: row?.source_kind === 'x_stream' ? row.source_config : { secret_name: '', rule: '' },
    cooldown_sec: row?.cooldown_sec ?? 0,
  }))
  let draft = $state(structuredClone(baseline))
  let custom = $state(untrack(() => !!row))
  let adding = $state(false)
  const xPresets = [
    { name: 'xMention', rule: '"Pontia" -is:retweet' },
    { name: 'xAccount', rule: 'from:github -is:retweet' },
  ] as const
  const valid = $derived(
    !adding &&
      !!draft.source_config.secret_name.trim() &&
      !!draft.source_config.rule.trim() &&
      Number.isInteger(draft.cooldown_sec) &&
      draft.cooldown_sec >= 0 &&
      draft.cooldown_sec <= 86400,
  )
</script>

<FormShell
  {row}
  {origin}
  {baseline}
  bind:draft
  bind:custom
  {valid}
  {adding}
  setupTitle={$t('trigger.xSetup')}
  fallback="X"
  testHint={(target) => $t('trigger.xTest', { target })}
>
  {#snippet children(presetName)}
    <SetupGuide steps={[
      { text: $t('trigger.xGet'), link: { href: 'https://developer.x.com/en/portal/dashboard', label: $t('trigger.xGetLink') } },
      { text: $t('trigger.xStore') },
      { text: $t('trigger.xFilter') },
    ]} />
    {#if !row}
      <fieldset>
        <legend class="mb-2 font-medium text-heading">{$t('trigger.presets')}</legend>
        <div class="flex flex-wrap gap-2">
          {#each xPresets as preset}
            {@const title = $t(`trigger.${preset.name}`)}
            <Button
              size="sm"
              variant="outline"
              onclick={() => {
                draft.source_config.rule = preset.rule
                presetName(title)
              }}
            >
              {title}
            </Button>
          {/each}
        </div>
      </fieldset>
    {/if}
    <SecretFields bearer bind:secret={draft.source_config.secret_name} bind:adding />
    <label class="grid gap-1.5">
      {$t('trigger.xRule')}
      <Input placeholder="from:username -is:retweet" bind:value={draft.source_config.rule} />
      <small class="text-muted-foreground">from:username -is:retweet · "pontia" lang:en</small>
    </label>
    <label class="grid gap-1.5">
      {$t('trigger.cooldownSeconds')}<Input
        type="number"
        min="0"
        max="86400"
        bind:value={draft.cooldown_sec}
      />
    </label>
  {/snippet}
  {#snippet preview(target, name)}
    <PushPreview {row} {draft} {target} {name} />{/snippet}
</FormShell>
