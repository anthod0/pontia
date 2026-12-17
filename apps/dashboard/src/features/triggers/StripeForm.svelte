<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import SetupGuide from './SetupGuide.svelte'
  import FormShell from './FormShell.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import WebhookUrl from './WebhookUrl.svelte'
  import SecretFields from './SecretFields.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import PushPreview from './PushPreview.svelte'
  import { commonInput } from './model'
  import type { Trigger, StripeInput } from '../../api/triggers'
  let { row, origin }: { row?: Trigger; origin?: App.PageState['triggerOrigin'] } = $props()
  const baseline = untrack((): StripeInput => ({
    ...commonInput(row, origin),
    source_kind: 'stripe',
    ...(!row && { disabled: true }),
    source_config: row?.source_kind === 'stripe' ? row.source_config : { secret_name: '' },
    cooldown_sec: row?.cooldown_sec ?? 0,
  }))
  let draft = $state(structuredClone(baseline))
  let custom = $state(untrack(() => !!row))
  const device = useDeviceRuntime()
  let adding = $state(false)
  const valid = $derived(!adding && (!row || !!draft.source_config.secret_name.trim()))
  $effect(() => {
    if (!row) draft.disabled = !draft.source_config.secret_name
  })
  const probe = createQuery(
    () => ({
      enabled: !row,
      queryKey: [device.id, 'webhookReadiness'],
      queryFn: ({ signal }) => device.api.webhookReadiness(signal),
    }),
    () => device.queryClient,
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
  setupTitle={$t('stripe.secret')}
  fallback="Stripe"
  testHint={(target) => $t('hook.test', { target })}
>
  <SetupGuide steps={[
    { text: $t(row ? 'hook.copyUrl' : 'stripe.create') },
    { text: $t('stripe.destination'), link: { href: 'https://dashboard.stripe.com/webhooks', label: $t('stripe.destinationLink') } },
    { text: $t('stripe.setup') },
  ]} />
  <SecretFields stripe bind:secret={draft.source_config.secret_name} bind:adding />
  {#snippet preview(target, name)}
    {#if row?.webhook}
      <WebhookUrl id={row.trigger_id} info={row.webhook} />
    {:else if probe.data?.remote_ready === false}
      <p class="text-muted-foreground">{$t('hook.remote')}</p>
    {/if}
    <PushPreview {row} {draft} {target} {name} summary="payment_intent.succeeded · evt_example (test)" />
  {/snippet}
</FormShell>
