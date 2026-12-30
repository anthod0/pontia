<script lang="ts">
  import SecretFields from './SecretFields.svelte'
  import { t } from '$lib/i18n'
  import { Input } from '$lib/components/ui/input'
  import { Button } from '$lib/components/ui/button'
  import Select from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { authLabel } from './model'
  import type { WebhookConfig, WebhookAuth } from '../../api/triggers'
  let { config = $bindable(), adding = $bindable() }: { config: WebhookConfig; adding: boolean } = $props()
  let busy = $state(false)
  const modes: WebhookAuth['mode'][] = ['hmac_sha256', 'standard_webhooks', 'header_token', 'basic_auth']
  const secret = $derived(config.auth.secret_name)
  function changeMode(mode: WebhookAuth['mode']) {
    config.auth = mode === 'basic_auth' ? { mode, username: '', secret_name: secret } : { mode, secret_name: secret }
    adding = false
  }
</script>

<div class="flex flex-wrap gap-1 rounded-action bg-muted p-1">
  {#each modes as mode}
    <Button
      class="flex-1"
      variant={config.auth.mode === mode ? 'outline' : 'ghost'}
      aria-pressed={config.auth.mode === mode}
      disabled={busy}
      onclick={() => {
        if (mode !== config.auth.mode) changeMode(mode)
      }}
    >
      {authLabel(mode, $t)}
    </Button>
  {/each}
</div>
{#if config.auth.mode === 'basic_auth'}
  <label class="grid gap-1.5 font-medium">
    {$t('hook.basicUsername')}<Input bind:value={config.auth.username} autocomplete="off" />
  </label>
  <small class="text-muted-foreground">{$t('hook.basicHint')}</small>
{:else if config.auth.mode === 'header_token'}
  <div class="grid gap-3 sm:grid-cols-[2fr_1fr]">
    <label class="grid gap-1.5 font-medium">
      {$t('hook.tokenHeader')}<Input
        placeholder="X-Webhook-Token"
        value={config.auth.header ?? ''}
        oninput={(event) => {
          if (config.auth.mode === 'header_token') config.auth.header = event.currentTarget.value || undefined
        }}
      />
    </label>
    <label class="grid gap-1.5 font-medium">
      {$t('trigger.prefix')}<Input bind:value={config.auth.prefix} />
    </label>
  </div>
  <small class="text-muted-foreground">{$t('hook.tokenHint')}</small>
{:else if config.auth.mode === 'hmac_sha256'}
  <div class="grid gap-3 sm:grid-cols-[2fr_1fr_1fr]">
    <label class="grid gap-1.5 font-medium">
      {$t('trigger.signatureHeader')}<Input
        placeholder="x-webhook-signature-256"
        bind:value={config.auth.header}
      />
    </label>
    <label class="grid gap-1.5 font-medium">
      {$t('trigger.prefix')}<Input placeholder="sha256=" bind:value={config.auth.prefix} />
    </label>
    <div class="grid min-w-0 gap-1.5">
      <span class="font-medium text-heading">{$t('trigger.encoding')}</span>
      <Select
        label={$t('trigger.encoding')}
        options={['hex', 'base64'] as const}
        keyOf={String}
        labelOf={String}
        value={config.auth.encoding ?? 'hex'}
        onValueChange={(v) => {
          if (config.auth.mode === 'hmac_sha256') config.auth.encoding = v as 'hex' | 'base64'
        }}
        triggerClass="w-full"
        disabled={busy}
      >
        {#snippet trigger()}{config.auth.mode === 'hmac_sha256' ? config.auth.encoding ?? 'hex' : ''}{/snippet}
        {#snippet option(v)}{v}{/snippet}
      </Select>
    </div>
  </div>
  <button
    class="justify-self-start text-13 text-primary hover:underline"
    onclick={() =>
      (config.auth = {
        mode: 'hmac_sha256',
        secret_name: secret,
        header: 'x-hub-signature-256',
        prefix: 'sha256=',
        encoding: 'hex',
      })}
  >
    {$t('trigger.githubFormat')}
  </button>
{/if}
{#key config.auth.mode}<SecretFields bind:secret={config.auth.secret_name} bind:adding bind:busy />{/key}
{#if config.auth.mode === 'standard_webhooks'}<small class="text-muted-foreground">
    {$t('hook.standard')}
  </small>{/if}
