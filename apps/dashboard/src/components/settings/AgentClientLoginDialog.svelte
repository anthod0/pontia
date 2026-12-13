<script lang="ts">
  import { showErrorToast } from '$lib/errorToast'
  import ChoiceCard from '$lib/components/ChoiceCard.svelte'
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import { copyText } from '$lib/copyText'
  import * as Dialog from '$lib/components/ui/dialog/index.js'
  import { Button } from '$lib/components/ui/button/index.js'
  import { Input } from '$lib/components/ui/input/index.js'
  import * as RadioGroup from '$lib/components/ui/radio-group/index.js'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import { createAgentClientLogin } from '../../features/agentClientLogin.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import { agentClientLoginFields } from '$lib/storage/kiroStartUrl'
  import type {
    AgentClientAuthField,
    AgentClientAuthStatus,
    AgentClientView,
  } from '../../api/types'

  let {
    open = $bindable(false),
    client,
    auth,
    onSignedIn,
  }: {
    open?: boolean
    client: AgentClientView
    auth: AgentClientAuthStatus
    onSignedIn: (auth: AgentClientAuthStatus) => void
  } = $props()

  const device = useDeviceRuntime()
  let selectedMethodId = $state('')
  let loginFields = $state<Record<string, string>>({})
  let sessionFields = $state<Record<string, string>>({})
  const login = createAgentClientLogin(
    () => ({
      startLogin: device.api.startAgentClientLogin,
      getLogin: device.api.getAgentClientLoginSession,
      streamLogin: device.api.streamAgentClientLoginSession,
      cancelLogin: device.api.cancelAgentClientLogin,
      submitLoginInput: device.api.submitAgentClientLoginInput,
    }),
    async target => {
      onSignedIn(await device.api.getAgentClientAuth(target))
      open = false
    },
    showErrorToast,
  )
  const session = $derived(login.sessions[client.id])
  const running = $derived(login.running(client))
  $effect(() => {
    if (session?.step.type === 'await_input') {
      sessionFields = Object.fromEntries(session.step.fields.map(field => [field.name, field.default_value ?? '']))
    }
  })
  let authorizationCode = $state('')

  const method = $derived(
    auth.methods.find((entry) => entry.id === selectedMethodId) ??
      auth.methods.find((entry) => entry.recommended) ??
      auth.methods[0],
  )
  $effect(() => {
    if (open) untrack(resetLogin)
  })

  function resetLogin() {
    const preferred = auth.methods.find((entry) => entry.recommended) ?? auth.methods[0]
    selectedMethodId = preferred?.id ?? ''
    loginFields = agentClientLoginFields(client, preferred)
    sessionFields = {}
    login.reset(client)
    authorizationCode = ''
  }

  function fieldOptions(field: AgentClientAuthField): Array<{ value: string; label: string }> {
    return field.kind.type === 'select' ? field.kind.options : []
  }

  function fieldOptionLabel(field: AgentClientAuthField, value: string): string {
    return fieldOptions(field).find((option) => option.value === value)?.label ?? field.placeholder ?? field.label
  }

  function selectMethod(id: string) {
    selectedMethodId = id
    const selected = auth.methods.find((entry) => entry.id === id)
    loginFields = agentClientLoginFields(client, selected)
  }

  function startLogin() {
    if (method) void login.start(client, method, loginFields)
  }

  function submitInput() {
    void login.submit(client, authorizationCode, sessionFields)
  }

  async function cancelLogin() {
    if (await login.cancel(client)) open = false
  }
</script>

<Dialog.Root
  bind:open
  onOpenChange={(next) => {
    if (!next && open) void cancelLogin()
  }}
>
  <ResponsiveDialog
    mode="sheet"
    dismiss={cancelLogin}
    class="ring-0 shadow-lg sm:max-w-md"
    aria-describedby={undefined}
  >
    <Dialog.Header>
      <Dialog.Title>{$t('clients.account.signInTitle', { name: client.name })}</Dialog.Title>
      <Dialog.Description>{$t('clients.account.signInDescription')}</Dialog.Description>
    </Dialog.Header>

    <div class="space-y-4 py-2">
      {#if session?.step.type === 'device_code'}
        <p class="text-sm text-muted-foreground">{$t('onboarding.clients.login.waiting')}</p>
        <div class="flex items-center gap-2 rounded-item bg-muted px-3 py-2">
          <code class="flex-1 text-center font-mono text-2xl tracking-[0.16em] text-heading">{session.step.user_code}</code>
          <Button variant="ghost" size="icon-sm" aria-label={$t('common.copy')} onclick={() => copyText(session?.step.type === 'device_code' ? session.step.user_code : '')}><CopyIcon /></Button>
        </div>
        <Button class="w-full" href={session.step.verification_url} target="_blank" rel="noreferrer">{$t('onboarding.clients.login.openPage')}<ArrowSquareOutIcon data-icon="inline-end" /></Button>
      {:else if session?.step.type === 'browser_redirect'}
        <p class="text-sm text-muted-foreground">{session.step.message ?? $t(session.step.relay_mode === 'paste_auth_code' ? 'clients.account.pasteAfterSignIn' : 'onboarding.clients.login.waiting')}</p>
        <Button class="w-full" href={session.step.auth_url} target="_blank" rel="noreferrer">{$t('onboarding.clients.login.openPage')}<ArrowSquareOutIcon data-icon="inline-end" /></Button>
        {#if session.step.relay_mode === 'paste_auth_code'}
          <label class="grid gap-1 text-sm"><span>{$t(session.method_id === 'antigravity_google' ? 'clients.account.codeOrCallbackUrl' : 'clients.account.authorizationCode')}</span>
            <Input type="password" bind:value={authorizationCode} required />
          </label>
        {/if}
      {:else if session?.step.type === 'await_input'}
        <p class="text-sm text-muted-foreground">{session.step.prompt}</p>
        {#each session.step.fields as field (field.name)}
          <label class="grid gap-1 text-sm"><span>{field.label}</span>
            {#if field.kind.type === 'select'}
              <ResponsiveSelect value={sessionFields[field.name] ?? ''} onValueChange={(value) => (sessionFields[field.name] = value)} label={field.label} options={fieldOptions(field)} keyOf={(option) => option.value} labelOf={(option) => option.label}>
                {#snippet trigger()}<span>{fieldOptionLabel(field, sessionFields[field.name] ?? '')}</span>{/snippet}
                {#snippet option(option)}{option.label}{/snippet}
              </ResponsiveSelect>
            {:else}
              <Input type={field.kind.type === 'secret' ? 'password' : field.kind.type === 'url' ? 'url' : 'text'} value={sessionFields[field.name] ?? ''} oninput={(event) => (sessionFields[field.name] = event.currentTarget.value)} placeholder={field.placeholder} required={field.required} />
            {/if}
          </label>
        {/each}
      {:else if session?.state === 'failed' || session?.state === 'timed_out'}
        <p class="text-sm text-warning" role="status">{session.step.type === 'failed' ? session.step.message : $t('onboarding.clients.login.expired')}</p>
      {:else}
        {#if auth.methods.length > 1}
          <RadioGroup.Root aria-label={$t('clients.install.method')} value={selectedMethodId} class="gap-2" onValueChange={selectMethod}>
            {#each auth.methods as option (option.id)}
              <ChoiceCard value={option.id} label={option.label} description={option.description} />
            {/each}
          </RadioGroup.Root>
        {/if}
        {#if method?.start_fields.length}
          {#each method.start_fields as field (field.name)}
            <label class="grid gap-1 text-sm"><span>{field.label}</span>
              {#if field.kind.type === 'select'}
                <ResponsiveSelect value={loginFields[field.name] ?? field.default_value ?? ''} onValueChange={(value) => (loginFields[field.name] = value)} label={field.label} options={fieldOptions(field)} keyOf={(option) => option.value} labelOf={(option) => option.label}>
                  {#snippet trigger()}<span>{fieldOptionLabel(field, loginFields[field.name] ?? field.default_value ?? '')}</span>{/snippet}
                  {#snippet option(option)}{option.label}{/snippet}
                </ResponsiveSelect>
              {:else}
                <Input type={field.kind.type === 'secret' ? 'password' : field.kind.type === 'url' ? 'url' : 'text'} value={loginFields[field.name] ?? field.default_value ?? ''} oninput={(event) => (loginFields[field.name] = event.currentTarget.value)} placeholder={field.placeholder} required={field.required} />
              {/if}
            </label>
          {/each}
        {/if}
      {/if}
    </div>

    <Dialog.Footer>
      <Button variant="outline" onclick={cancelLogin}>{$t(running ? 'onboarding.clients.login.cancel' : 'common.cancel')}</Button>
      {#if session?.step.type === 'await_input' || (session?.step.type === 'browser_redirect' && session.step.relay_mode === 'paste_auth_code')}
        <Button disabled={session.step.type === 'browser_redirect' && !authorizationCode.trim()} onclick={submitInput}>{$t('common.continue')}</Button>
      {:else if !running}
        <Button onclick={startLogin}>{#if session?.state === 'failed' || session?.state === 'timed_out'}{$t('onboarding.clients.login.retry')}{:else}{$t('clients.account.signIn')}{/if}</Button>
      {:else}
        <Button disabled><CircleNotchIcon data-icon="inline-start" class="animate-spin" />{$t('clients.account.signingIn')}</Button>
      {/if}
    </Dialog.Footer>
  </ResponsiveDialog>
</Dialog.Root>
