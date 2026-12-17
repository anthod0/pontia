<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import type { LinearInput, Trigger } from '../../api/triggers'
  import SetupGuide from './SetupGuide.svelte'
  import FormShell from './FormShell.svelte'
  import SecretFields from './SecretFields.svelte'
  import PushPreview from './PushPreview.svelte'
  import WebhookUrl from './WebhookUrl.svelte'
  import { commonInput } from './model'

  let { row, origin }: { row?: Trigger; origin?: App.PageState['triggerOrigin'] } = $props()
  const baseline = untrack((): LinearInput => ({
    ...commonInput(row, origin),
    source_kind: 'linear',
    source_config: row?.source_kind === 'linear' ? row.source_config : { secret_name: '' },
    cooldown_sec: row?.cooldown_sec ?? 0,
  }))
  let draft = $state(structuredClone(baseline))
  let custom = $state(untrack(() => !!row))
  let adding = $state(false)
  const valid = $derived(!adding && !!draft.source_config.secret_name.trim())
</script>

<FormShell
  {row}
  {origin}
  {baseline}
  bind:draft
  bind:custom
  {valid}
  {adding}
  setupTitle={$t('trigger.linearSetup')}
  fallback="Linear"
  testHint={(target) => $t('hook.test', { target })}
>
  <SetupGuide steps={[
    { text: $t(row ? 'hook.copyUrl' : 'hook.create') },
    { text: $t('trigger.linearGuide'), link: { href: 'https://linear.app/settings/api', label: $t('trigger.linearGuideLink') } },
    { text: $t('trigger.linearFinish') },
  ]} />
  <SecretFields bind:secret={draft.source_config.secret_name} bind:adding />
  {#snippet preview(target, name)}
    {#if row?.webhook}
      <WebhookUrl id={row.trigger_id} info={row.webhook} />
    {:else}
      <div class="grid gap-2">
        <strong>Webhook URL</strong>
        <p class="text-muted-foreground">{$t('hook.urlHint')}</p>
      </div>
    {/if}
    <PushPreview {row} {draft} {target} {name} />
  {/snippet}
</FormShell>
