<script lang="ts">
  import { onDestroy } from 'svelte'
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
  import { readSseFrames } from '../../services/readSse'
  import { useDeviceRuntime } from '../../device/context'
  import { agentClientLoginFields, rememberKiroIamStartUrl } from '$lib/storage/kiroStartUrl'
  import type {
    AgentClientAuthField,
    AgentClientAuthSession,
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
  let session = $state<AgentClientAuthSession | null>(null)
  let error = $state('')
  let streamController = $state<AbortController | null>(null)
  let finishing = $state(false)
  let authorizationCode = $state('')

  const method = $derived(
    auth.methods.find((entry) => entry.id === selectedMethodId) ??
      auth.methods.find((entry) => entry.recommended) ??
      auth.methods[0],
  )
  const running = $derived(
    session !== null && !['succeeded', 'failed', 'cancelled', 'timed_out'].includes(session.state),
  )

  $effect(() => {
    if (!open) return
    const preferred = auth.methods.find((entry) => entry.recommended) ?? auth.methods[0]
    selectedMethodId = preferred?.id ?? ''
    loginFields = agentClientLoginFields(client, preferred)
    sessionFields = {}
    session = null
    error = ''
    finishing = false
    authorizationCode = ''
  })

  onDestroy(() => streamController?.abort())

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

  async function finishLogin() {
    if (finishing) return
    finishing = true
    try {
      const refreshed = await device.api.getAgentClientAuth(client)
      onSignedIn(refreshed)
      open = false
    } catch (cause) {
      finishing = false
      throw cause
    }
  }

  async function startLogin() {
    if (!method || running) return
    error = ''
    try {
      const fields = Object.fromEntries(
        method.start_fields.map((field) => [field.name, loginFields[field.name] ?? '']),
      )
      rememberKiroIamStartUrl(client, method, fields)
      session = await device.api.startAgentClientLogin(client, method.id, fields)
      if (session.state === 'succeeded' && session.step.type === 'succeeded') {
        await finishLogin()
        return
      }
      if (['failed', 'cancelled', 'timed_out'].includes(session.state)) return

      streamController?.abort()
      streamController = new AbortController()
      const response = await device.api.streamAgentClientLoginSession(
        client,
        session.session_id,
        streamController.signal,
      )
      await readSseFrames(response.body!, (frame) => {
        session = JSON.parse(frame.data) as AgentClientAuthSession
        if (session.step.type === 'await_input') {
          sessionFields = Object.fromEntries(
            session.step.fields.map((field) => [field.name, field.default_value ?? '']),
          )
        }
      })
      if (!['succeeded', 'failed', 'cancelled', 'timed_out'].includes(session.state)) {
        session = await device.api.getAgentClientLoginSession(client, session.session_id)
      }
      if (session.state === 'succeeded' && session.step.type === 'succeeded') {
        await finishLogin()
      }
    } catch (cause) {
      if (!streamController?.signal.aborted) {
        error = cause instanceof Error ? cause.message : String(cause)
      }
    } finally {
      streamController = null
    }
  }

  async function submitInput() {
    if (!session || (session.step.type !== 'await_input' && session.step.type !== 'browser_redirect')) return
    error = ''
    try {
      session = await device.api.submitAgentClientLoginInput(
        client,
        session.session_id,
        session.step.type === 'browser_redirect'
          ? { type: 'auth_code', code: authorizationCode }
          : { type: 'fields', values: sessionFields },
      )
      if (session.state === 'succeeded' && session.step.type === 'succeeded') {
        await finishLogin()
      }
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause)
    }
  }

  async function cancelLogin() {
    if (session && running) {
      session = await device.api.cancelAgentClientLogin(client, session.session_id)
    }
    streamController?.abort()
    open = false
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
          <RadioGroup.Root value={selectedMethodId} class="gap-2" onValueChange={selectMethod}>
            {#each auth.methods as option (option.id)}
              <label class="flex cursor-pointer items-start gap-2 rounded-item border p-2"><RadioGroup.Item value={option.id} class="mt-0.5" /><span><span class="block text-sm font-medium">{option.label}</span>{#if option.description}<span class="block text-xs text-muted-foreground">{option.description}</span>{/if}</span></label>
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
      {#if error}<p class="text-sm text-destructive" role="alert">{error}</p>{/if}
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
