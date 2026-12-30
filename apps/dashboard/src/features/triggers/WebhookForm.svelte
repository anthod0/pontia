<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import SetupGuide from './SetupGuide.svelte'
  import FormShell from './FormShell.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import Hook from 'phosphor-svelte/lib/WebhooksLogoIcon'
  import WebhookUrl from './WebhookUrl.svelte'
  import WebhookFields from './WebhookFields.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import PushPreview from './PushPreview.svelte'
  import { commonInput } from './model'
  import type { Trigger, WebhookInput } from '../../api/triggers'
  let { row, origin }: { row?: Trigger; origin?: App.PageState['triggerOrigin'] } = $props()
  const baseline = untrack((): WebhookInput => ({
    ...commonInput(row, origin),
    source_kind: 'webhook',
    source_config:
      row?.source_kind === 'webhook'
        ? row.source_config
        : { preset: 'generic', auth: { mode: 'hmac_sha256', secret_name: '' } },
    cooldown_sec: row?.cooldown_sec ?? 0,
  }))
  let draft = $state(structuredClone(baseline))
  let custom = $state(untrack(() => !!row))
  const device = useDeviceRuntime()
  let adding = $state(false)
  const auth = $derived(draft.source_config.auth)
  const token = $derived(auth.mode === 'header_token')
  const basic = $derived(auth.mode === 'basic_auth')
  const valid = $derived(
    !adding &&
      (auth.mode === 'basic_auth'
        ? !!auth.username && !/[:\p{Cc}]/u.test(auth.username)
        : auth.mode === 'standard_webhooks' || auth.header === undefined || !!auth.header.trim()),
  )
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
  setupTitle={$t(token || basic ? 'hook.auth' : 'hook.setup')}
  fallback="Webhook"
  testHint={(target) => $t('hook.test', { target })}
>
  <SetupGuide steps={[
    { text: $t(row ? 'hook.copyUrl' : 'hook.create') },
    { text: $t(basic ? 'hook.basicSender' : token ? 'hook.tokenSender' : 'hook.sender') },
    { text: $t(basic ? 'hook.basicFinish' : token ? 'hook.tokenFinish' : 'hook.finish') },
  ]} />
  <WebhookFields bind:config={draft.source_config} bind:adding />{#snippet preview(target, name)}
    <div class="grid gap-2">
      {#if row?.webhook}<WebhookUrl id={row.trigger_id} info={row.webhook} />{:else}
        <strong class="flex items-center gap-2"><Hook />Webhook URL</strong>
        <p class="text-muted-foreground">
          {$t(probe.data?.remote_ready === false ? 'hook.remote' : 'hook.urlHint')}
        </p>{/if}
    </div>
    <PushPreview {row} {draft} {target} {name} />{/snippet}
</FormShell>
