<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import SetupGuide from './SetupGuide.svelte'
  import FormShell from './FormShell.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import Hook from 'phosphor-svelte/lib/WebhooksLogoIcon'
  import WebhookUrl from './WebhookUrl.svelte'
  import SecretFields from './SecretFields.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import PushPreview from './PushPreview.svelte'
  import { commonInput } from './model'
  import type { Trigger, ShopifyInput } from '../../api/triggers'
  let { row, origin }: { row?: Trigger; origin?: App.PageState['triggerOrigin'] } = $props()
  const baseline = untrack((): ShopifyInput => ({
    ...commonInput(row, origin),
    source_kind: 'shopify',
    source_config:
      row?.source_kind === 'shopify'
        ? row.source_config
        : { secret_name: '' },
    cooldown_sec: row?.cooldown_sec ?? 0,
  }))
  let draft = $state(structuredClone(baseline))
  let custom = $state(untrack(() => !!row))
  const device = useDeviceRuntime()
  let adding = $state(false)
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
  valid={!adding}
  {adding}
  setupTitle={$t('hook.setup')}
  fallback="Shopify"
  testHint={(target) => $t('hook.test', { target })}
>
  <SetupGuide steps={[
    { text: $t(row ? 'hook.copyUrl' : 'hook.create') },
    { text: $t('trigger.shopifySetup'), link: { href: 'https://shopify.dev/docs/apps/build/webhooks/subscribe', label: $t('trigger.shopifySetupLink') } },
    { text: $t('trigger.shopifyFinish') },
  ]} />
  <SecretFields importLabel={$t('trigger.shopifySecret')} bind:secret={draft.source_config.secret_name} bind:adding />{#snippet preview(target, name)}
    <div class="grid gap-2">
      {#if row?.webhook}<WebhookUrl id={row.trigger_id} info={row.webhook} />{:else}
        <strong class="flex items-center gap-2"><Hook />Webhook URL</strong>
        <p class="text-muted-foreground">
          {$t(probe.data?.remote_ready === false ? 'hook.remote' : 'hook.urlHint')}
        </p>{/if}
    </div>
    <PushPreview summary="orders/create · example.myshopify.com · #1001" {row} {draft} {target} {name} />{/snippet}
</FormShell>
