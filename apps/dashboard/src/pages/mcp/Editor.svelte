<script lang="ts">
  import { devicePreset, loopbackPreset } from './catalog'
  import CallbackUrl from './CallbackUrl.svelte'
  import { untrack } from 'svelte'
  import * as Collapsible from '$lib/components/ui/collapsible'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import OAuthStatus from './OAuthStatus.svelte'
  import FieldValue from './FieldValue.svelte'
  import { currentLocale, t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { Badge } from '$lib/components/ui/badge'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import * as ToggleGroup from '$lib/components/ui/toggle-group'
  import ResponsiveMultiSelect from '$lib/components/ui/overlay/ResponsiveMultiSelect.svelte'
  import ClientIcon from '../../components/chat/ClientIcon.svelte'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import GlobeIcon from 'phosphor-svelte/lib/GlobeIcon'
  import TerminalIcon from 'phosphor-svelte/lib/TerminalIcon'
  import BroadcastIcon from 'phosphor-svelte/lib/BroadcastIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import type { McpServerInput, McpServerView, WorkspaceView } from '../../api/types'
  import { type Client, clientScope, draft, input, validUrl } from './model'
  import Fields from './Fields.svelte'
  import PasteConfig from './PasteConfig.svelte'

  let {
    server,
    clients,
    workspaces,
    mobile,
    busy,
    error,
    save,
    login,
    logout,
    cancel,
    remove
  }: {
    server?: McpServerView
    clients: Client[]
    workspaces: WorkspaceView[]
    mobile: boolean
    busy: boolean
    error: string
    save: (body: McpServerInput, login: boolean, loopback: boolean) => void
    login: (loopback: boolean) => void
    logout: () => void
    cancel: () => void
    remove: () => void
  } = $props()
  const custom = $derived(!server || (!server.preset_id && !devicePreset(server)))
  let loopback = $state(untrack(() => custom || (!!server && loopbackPreset(server))))
  const form = $state(draft(untrack(() => server)))
  const stdio = $derived(form.transport === 'stdio')
  const oauth = $derived(!stdio && form.auth === 'oauth')
  const status = $derived(server?.oauth)
  const grantedScopes = $derived(status?.granted_scope?.match(/\S+/g))
  const changed = $derived(!server || JSON.stringify(input(form)) !== JSON.stringify(input(draft(server))))
  const options = $derived(
    workspaces.map((w) => ({
      id: w.workspace_id,
      label: w.name ?? w.display_path,
      detail: mobile ? undefined : w.canonical_path,
      mono: true
    }))
  )
  const scope = $derived(clientScope(clients, form.clients, $t))
  const names = $derived((stdio ? form.env : form.headers).map((row) => row.name))
  const invalid = $derived(form.workspace_ids?.length === 0 || form.clients?.length === 0)
  const problem = $derived(
    oauth && names.some(name => name.trim().toLowerCase() === 'authorization') ? $t('mcp.authorization')
    : oauth && form.secret.value && !form.clientId.trim() ? $t('mcp.idRequired')
    : !stdio && form.url && !validUrl(form.url)
      ? $t('mcp.invalidUrl')
      : new Set(names).size !== names.length
        ? $t('mcp.duplicate')
        : ''
  )
  const hint = 'text-xs font-normal text-muted-foreground'
  const label = 'grid gap-1.5 text-sm font-medium'
</script>

<form
  class="mx-auto w-full max-w-[784px] space-y-5 text-sm [&_input]:max-md:min-h-11"
  onsubmit={(event) => {
    event.preventDefault()
    if (invalid || problem || busy) return
    const signIn = event.submitter?.getAttribute('name') === 'login'
    if (signIn && !changed) login(loopback)
    else save(input(form), signIn, loopback)
  }}
>
  {#if !mobile}
    <div>
      <Button variant="ghost" size="sm" class="-ml-2 text-muted-foreground" disabled={busy} onclick={cancel}>
        <CaretLeftIcon />{$t('mcp.title')}
      </Button>
      <h2 class="mt-2 text-xl font-semibold wrap-anywhere">
        {server ? $t('mcp.edit', { name: server.name }) : $t('mcp.add')}
      </h2>
    </div>
  {/if}
  {#if !server}
    <PasteConfig apply={next => Object.assign(form, next, { clients: form.clients, workspace_ids: form.workspace_ids })} />
  {/if}
  <label class={label}>
    {$t('profiles.name')}
    <Input class="font-mono" required pattern=".*\S.*" bind:value={form.name} />
    <span class={hint}>{$t('mcp.nameHint')}</span>
  </label>
  <div class={label}>
    {$t('mcp.transport')}
    <ToggleGroup.Root
      type="single"
      variant="outline"
      size="sm"
      aria-label={$t('mcp.transport')}
      class="max-md:w-full"
      bind:value={
        () => form.transport,
        (v) => {
          if (v === 'stdio' || v === 'http' || v === 'sse') form.transport = v
        }
      }
    >
      <ToggleGroup.Item value="stdio" class="max-md:h-11 max-md:flex-1"><TerminalIcon />stdio</ToggleGroup.Item>
      <ToggleGroup.Item value="http" class="max-md:h-11 max-md:flex-1"><GlobeIcon />HTTP</ToggleGroup.Item>
      <ToggleGroup.Item value="sse" class="max-md:h-11 max-md:flex-1"><BroadcastIcon />SSE</ToggleGroup.Item>
    </ToggleGroup.Root>
    <p class={hint}>{$t(`mcp.${form.transport}`)}</p>
  </div>
  {#if stdio}
    <label class={label}>
      {$t('mcp.command')}<Input class="font-mono" required pattern=".*\S.*" bind:value={form.command} />
    </label>
    <div class={label}>
      {$t('mcp.args')}
      {#each form.args as arg, i (arg)}
        <div class="flex items-center gap-2">
          <Input class="font-mono" aria-label={$t('mcp.args')} bind:value={arg.value} />
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={$t('common.remove')}
            onclick={() => form.args.splice(i, 1)}
          >
            <XIcon />
          </Button>
        </div>
      {/each}
      <Button class="justify-self-start" variant="ghost" size="sm" onclick={() => form.args.push({ value: '' })}>
        <PlusIcon />{$t('mcp.addArg')}
      </Button>
    </div>
  {:else}
    <label class={label}>URL<Input type="url" class="font-mono" required bind:value={form.url} /></label>
    {#each form.querySecrets as row (row.name)}
      <label class={label}>{$t('mcp.secret')} (?{row.name})
        <Input type="password" autocomplete="off" required={!row.saved || form.url !== server?.url}
          placeholder={row.saved ? '••••••••' : $t('mcp.paste')} bind:value={row.value} />
      </label>
    {/each}
  {/if}
  <hr />
  <section>
    <h3 class="font-semibold">{$t('mcp.scope')}</h3>
    <p class="mt-1 mb-4 {hint}">{$t('mcp.scopeHint')}</p>
    <div class="grid gap-5 md:grid-cols-2">
      <ResponsiveMultiSelect
        label={$t('mcp.workspaces')}
        hint={$t('mcp.workspaceHint')}
        all={$t('mcp.allWorkspaces')}
        future={$t('mcp.futureWorkspaces')}
        {options}
        bind:value={form.workspace_ids}
      >
        {#snippet icon()}<FolderIcon class="size-4 shrink-0" />{/snippet}
        {#snippet summary()}
          {#if !form.workspace_ids}{$t('mcp.allWorkspaces')}
          {:else if !form.workspace_ids.length}{$t('mcp.noWorkspaces')}
          {:else}<span class="text-muted-foreground">
              {$t('mcp.selected', { count: form.workspace_ids.length })}
            </span>{form.workspace_ids
              .map((id) => options.find((o) => o.id === id)?.label ?? id)
              .join($t('mcp.join'))}{/if}
        {/snippet}
      </ResponsiveMultiSelect>
      <ResponsiveMultiSelect
        label={$t('mcp.clients')}
        hint={$t('mcp.clientHint')}
        all={$t('mcp.allClients')}
        future={$t('mcp.futureClients')}
        options={scope.options}
        bind:value={() => scope.value, (value) => form.clients = value}
      >
        {#snippet icon(id)}
          {@const client = scope.options.find(c => c.id === id)}
          <ClientIcon clientType={client?.clientType} clientKey={client?.clientKey} />
        {/snippet}
        {#snippet summary()}
          {#if !form.clients}{$t('mcp.allClients')}
          {:else if !form.clients.length}{$t('mcp.noClients')}
          {:else}{scope.summary}{/if}
        {/snippet}
        {#snippet footer()}
          <hr class="my-1" />
          <div class="flex items-center gap-2.5 px-2 py-2 text-muted-foreground">
            <Checkbox disabled aria-label="OpenCode" /><ClientIcon clientType="opencode" />
            <span class="flex-1">OpenCode<small class="block text-xs">{$t('mcp.unsupportedHint')}</small></span>
            <Badge variant="secondary">{$t('mcp.unsupported')}</Badge>
          </div>
        {/snippet}
      </ResponsiveMultiSelect>
    </div>
  </section>
  <hr />
  {#if !stdio}
    <div class={label}>
      {$t('mcp.auth')}
      <ToggleGroup.Root type="single" variant="outline" size="sm" aria-label={$t('mcp.auth')} class="max-md:w-full"
        bind:value={() => form.auth, v => { if (v === 'none' || v === 'oauth') form.auth = v }}>
        <ToggleGroup.Item value="none" class="max-md:h-11 max-md:flex-1 max-md:whitespace-normal">{$t('mcp.none')}</ToggleGroup.Item>
        <ToggleGroup.Item value="oauth" class="max-md:h-11 max-md:flex-1 max-md:whitespace-normal">{$t('mcp.oauth')}</ToggleGroup.Item>
      </ToggleGroup.Root>
    </div>
    {#if oauth}
      <section class="space-y-3 rounded-item border p-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <OAuthStatus oauth={status} />
          <div class="flex flex-wrap gap-2">
            {#if status && status.status !== 'unauthenticated'}
              <Button variant="outline" disabled={busy} onclick={logout}>{$t('mcp.logout')}</Button>
            {/if}
            <Button type="submit" name="login" disabled={busy || invalid || !!problem}>
              {$t(changed ? 'mcp.saveLogin' : status?.status === 'unauthenticated' ? 'mcp.login' : 'mcp.relogin')}
            </Button>
          </div>
        </div>
        {#if custom}
          <div class={label}>
            {$t('mcp.loginMethod')}
            <ToggleGroup.Root type="single" variant="outline" size="sm" aria-label={$t('mcp.loginMethod')} class="max-md:w-full"
              disabled={busy} bind:value={() => loopback ? 'paste' : 'auto', v => { if (v) loopback = v === 'paste' }}>
              <ToggleGroup.Item value="paste" class="max-md:h-11 max-md:flex-1 max-md:whitespace-normal">{$t('mcp.pasteLogin')}</ToggleGroup.Item>
              <ToggleGroup.Item value="auto" class="max-md:h-11 max-md:flex-1 max-md:whitespace-normal">{$t('mcp.autoLogin')}</ToggleGroup.Item>
            </ToggleGroup.Root>
          </div>
        {/if}
        {#if status?.authorized_at}
          <dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-xs wrap-anywhere">
            <dt class={hint}>{$t('mcp.authorized')}</dt><dd>{new Date(status.authorized_at * 1000).toLocaleString($currentLocale)}</dd>
            {#if status.expires_at}<dt class={hint}>{$t('mcp.expires')}</dt><dd>{new Date(status.expires_at * 1000).toLocaleString($currentLocale)}</dd>{/if}
          </dl>
          {#if grantedScopes}
            <Collapsible.Root class="border-t pt-3">
              <Collapsible.Trigger class="group flex w-full items-center justify-between gap-2 text-left font-medium">
                {$t('mcp.granted', { count: grantedScopes.length })}<CaretDownIcon class="shrink-0 group-data-[state=open]:rotate-180" />
              </Collapsible.Trigger>
              <Collapsible.Content class="pt-3 font-mono text-xs wrap-anywhere">
                {grantedScopes.join(' ')}
              </Collapsible.Content>
            </Collapsible.Root>
          {/if}
        {/if}
        <Collapsible.Root class="border-t pt-3">
          <Collapsible.Trigger class="group flex w-full items-center justify-between gap-2 text-left font-medium">
            {$t('mcp.custom')}<CaretDownIcon class="shrink-0 group-data-[state=open]:rotate-180" />
          </Collapsible.Trigger>
          <Collapsible.Content class="grid gap-3 pt-3">
            <label class={label}>Client ID<Input autocomplete="off" bind:value={form.clientId} /></label>
            <div class={label}>Client Secret
              <FieldValue row={form.secret} label="Client Secret" clear={() => {
                form.secret.saved = undefined
                form.clearSecret = true
              }} />
            </div>
            <label class={label}>Scopes<Input placeholder={$t('mcp.scopesHint')} bind:value={form.scopes} /></label>
            {#if !loopback}<CallbackUrl />{/if}
          </Collapsible.Content>
        </Collapsible.Root>
      </section>
    {/if}
    <hr />
  {/if}
  <Fields rows={stdio ? form.env : form.headers} {stdio} {mobile} />
  <hr />
  {#if oauth}<p class={hint}>{$t('mcp.oauthEffective')}</p>{/if}
  {#if server && mobile}{@render deleteButton()}{/if}
  <div class="max-md:sticky max-md:-bottom-4 max-md:z-10 max-md:bg-surface max-md:pt-3 max-md:pb-4">
    {#if problem || error}<p role="alert" class="mb-3 text-destructive">{problem || error}</p>{/if}
    <div class="flex items-center gap-2">
      {#if !mobile}
        {#if server}{@render deleteButton()}{/if}
        <span class="ml-auto {hint}">{#if !oauth}{$t('mcp.effective')}{/if}</span>
        <Button variant="outline" disabled={busy} onclick={cancel}>{$t('common.cancel')}</Button>
      {/if}
      <Button type="submit" class="max-md:h-11 max-md:w-full" disabled={busy || invalid || !!problem}>
        {$t('common.save')}
      </Button>
    </div>
  </div>
</form>
{#snippet deleteButton()}
  <Button variant="ghost" class="text-destructive" disabled={busy} onclick={remove}>
    <TrashIcon />{$t('mcp.delete')}
  </Button>
{/snippet}
