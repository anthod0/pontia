<script lang="ts">
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import { createQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import { Switch } from '$lib/components/ui/switch'
  import * as Item from '$lib/components/ui/item'
  import PasteCallbackDialog from '../../../pages/mcp/PasteCallbackDialog.svelte'
  import DeviceLoginDialog from '../../../pages/mcp/DeviceLoginDialog.svelte'

  import PresetGrid from '../../../pages/mcp/PresetGrid.svelte'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import MobileSwipeRow from '$lib/mobile/MobileSwipeRow.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { useMobileHeader } from '../../../shell/mobile/header'
  import { useDeviceRuntime } from '../../../device/context'

  import type { McpServerView, McpServerInput } from '../../../api/types'


  import LoginChoices from '../../../pages/mcp/LoginChoices.svelte'
  import { devicePreset } from '../../../pages/mcp/catalog'
  import OAuthStatus from '../../../pages/mcp/OAuthStatus.svelte'
  import Editor from '../../../pages/mcp/Editor.svelte'
  import { clientScope, isConnected } from '../../../pages/mcp/model'
  import KeyIcon from 'phosphor-svelte/lib/KeyIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import ShieldCheckIcon from 'phosphor-svelte/lib/ShieldCheckIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'

  import { useMcpConnections } from '../../../pages/mcp/connections.svelte'
  const device = useDeviceRuntime()
  const stack = useMobileStack()
  const header = stack && useMobileHeader()
  const clients = createQuery(
    () => ({
      queryKey: ['agent-clients'],
      queryFn: () => device.api.listAgentClients()
    }),
    () => device.queryClient
  )
  const spaces = device.workspaceQueries.createWorkspacesQuery()
  const workspaces = $derived(spaces.data?.filter((w) => w.state === 'active') ?? [])
  let editing = $state.raw<McpServerView | 'new'>()
  let deleting = $state.raw<McpServerView>()
  const flow = useMcpConnections({saved(keepOpen) {
    deleting = undefined
    if (editing && !keepOpen) close()
  }})
  const {servers, mutate, authorize, connect, saveSecret} = flow
  const rows = $derived(flow.rows)
  const busy = $derived(flow.busy)
  const error = $derived(flow.error)
  let editorId = ''
  $effect(() => {
    header?.action.set(add)
    return () => header?.action.set(null)
  })

  function edit(server?: McpServerView) {
    flow.clearError()
    editing = server ?? 'new'
    if (stack)
      editorId = stack.open({
        title: server ? $t('mcp.edit', { name: server.name }) : $t('mcp.add'),
        content: editor,
        dismiss: () => {
          editing = undefined
          flow.clearError()
        }
      })
  }
  function close() {
    if (stack) stack.release(editorId)
    else editing = undefined
    flow.clearError()
  }
  function confirm(server: McpServerView) {
    flow.clearError()
    deleting = server
  }
  function save(body: McpServerInput, signIn: boolean, loopback: boolean) {
    const current = editing
    if (!current) return
    const persist = async () => {
      const { mcp_server } = current === 'new' ? await device.api.createMcpServer(body) : await device.api.updateMcpServer(current.id, body)
      return mcp_server.id
    }
    if (!signIn) return void mutate(persist)
    void mutate(() => authorize(body, async () => {
      const id = await persist()
      close()
      void servers.refetch()
      return id
    }, loopback))
  }
  function logout(server: McpServerView) {
    void mutate(async () => {
      const { mcp_server } = await device.api.logoutMcpOAuth(server.id)
      editing = mcp_server
    }, { keepOpen: true })
  }
  function workspaceName(id: string) {
    const space = workspaces.find((w) => w.workspace_id === id)
    return space?.name ?? space?.display_path ?? id
  }
</script>


{#snippet add()}
  <Button
    class={stack ? 'mobile-glass size-11 rounded-full' : ''}
    aria-label={$t('mcp.addCustom')}
    size={stack ? 'icon' : 'default'}
    variant={stack ? 'ghost' : 'default'}
    disabled={busy || spaces.isPending || !!spaces.error || clients.isPending || !!clients.error}
    onclick={() => edit()}
  >
    <PlusIcon />{#if !stack}{$t('mcp.addCustom')}{/if}
  </Button>
{/snippet}
{#snippet editor()}
  {#if editing}
    {@const server = editing === 'new' ? undefined : editing}
    <Editor
      {server}
      clients={clients.data ?? []}
      {workspaces}
      mobile={!!stack}
      {busy}
      error={deleting ? '' : error}
      {save}
      login={(loopback) => server && mutate(() => authorize(server, server.id, loopback))}
      logout={() => server && logout(server)}
      cancel={close}
      remove={() => server && confirm(server)}
    />
  {/if}
{/snippet}

{#snippet row(server: McpServerView)}
  {@const secrets = [...Object.values(server.env), ...Object.values(server.headers), ...Object.values(server.query_secrets ?? {})].filter((v) => v.kind === 'secret')}
  {@const missing = secrets.filter((v) => !v.is_set).length}
  {@const needsLogin = server.auth_mode === 'oauth' && !isConnected(server.oauth?.status)}
  {@const customLogin = needsLogin && !server.preset_id && !devicePreset(server)}
  {@const unbound = server.workspace_ids?.length === 0}
  {@const scope = clientScope(clients.data ?? [], server.clients, $t)}
  <Item.Root class="min-h-14 flex-nowrap rounded-none bg-surface px-0 py-2.5">
    <Item.Content class="min-w-0">
      <button class="grid gap-1 text-left" disabled={busy} onclick={() => edit(server)}>
        <span class="flex min-w-0 items-center gap-2 font-medium" class:opacity-55={!server.enabled}>
          <span class="truncate">{server.name}</span><Badge class="font-mono" variant="outline">
            {server.transport}
          </Badge>
        </span>
        <span class="truncate font-mono text-xs text-muted-foreground" class:opacity-55={!server.enabled}>
          {server.url ?? [server.command, ...(server.args ?? [])].join(' ')}
        </span>
        <span class="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
          {#if unbound}<span class="text-warning-foreground">{$t('mcp.unbound')}</span>
          {:else}<span class="flex min-w-0 items-center gap-1">
              <FolderIcon class="shrink-0" /><span class="truncate">
                {server.workspace_ids?.map(workspaceName).join($t('mcp.join')) ?? $t('mcp.allWorkspaces')}
              </span>
            </span>{/if}
          {#if secrets.length}<span class="flex items-center gap-1">
              <KeyIcon />{$t('mcp.secrets', { count: secrets.length })}
            </span>{/if}
          {#if missing}<span class="text-warning-foreground">{$t('mcp.missing', { count: missing })}</span>{/if}
          {scope.summary}
          {#if !server.enabled}{$t('mcp.disabled')}{/if}
        </span>
        {#if server.auth_mode === 'oauth'}<OAuthStatus oauth={server.oauth} />{/if}
      </button>
      {#if customLogin}
        <LoginChoices {busy} login={(loopback) => mutate(() => authorize(server, server.id, loopback))} />
      {/if}
    </Item.Content>
    <Item.Actions class="gap-2">
      <Switch
        aria-label={server.name}
        disabled={busy || unbound}
        bind:checked={
          () => server.enabled, (enabled) => void mutate(() => device.api.setMcpServerEnabled(server.id, enabled))
        }
      />
      <Menu.Root>
        <Menu.Trigger disabled={busy} class="grid size-8 place-items-center rounded-action hover:bg-muted" aria-label={$t('bots.moreActions') + ' · ' + server.name}>
          <DotsThreeVerticalIcon class="size-5" />
        </Menu.Trigger>
        <Menu.Content align="end" class="w-max min-w-40">
          {#if needsLogin && !customLogin}
            <Menu.Item onSelect={() => void mutate(() => authorize(server, server.id))}>
              <KeyIcon />{$t(server.oauth?.status === 'unauthenticated' ? 'mcp.login' : 'mcp.relogin')}
            </Menu.Item>
          {/if}
          <Menu.Item onSelect={() => edit(server)}><PencilSimpleIcon />{$t('common.edit')}</Menu.Item>
          <Menu.Separator />
          <Menu.Item variant="destructive" onSelect={() => confirm(server)}><TrashIcon />{$t('mcp.delete')}…</Menu.Item>
        </Menu.Content>
      </Menu.Root>
    </Item.Actions>
  </Item.Root>
{/snippet}

{#if editing && !stack}
  {@render editor()}
{:else}
  <section class="mx-auto w-full max-w-[1040px]">
    {#if !stack}
      <div class="flex items-center justify-between gap-4">
        <h1 class="text-2xl font-semibold">{$t('mcp.title')}</h1>
        {@render add()}
      </div>
    {/if}
    {#if servers.isPending || spaces.isPending || clients.isPending}<LoadingRows />
    {:else if servers.error || spaces.error || clients.error}
      <p role="alert" class="text-destructive">{servers.error?.message ?? spaces.error?.message ?? clients.error?.message}</p>
      <Button
        onclick={() => {
          void servers.refetch()
          void spaces.refetch()
          void clients.refetch()
        }}
      >
        {$t('common.retry')}
      </Button>
    {:else}
      <p class="mt-1 mb-5 text-sm text-muted-foreground">{$t('mcp.intro')}</p>
      {#if error && !editing && !deleting}<p role="alert" class="text-sm text-destructive">{error}</p>{/if}
      {#if rows.length}
        <h3 class="text-sm font-medium">{$t('mcp.configured')} ({rows.length})</h3>
        <Item.Group class="mb-6 gap-0">
          {#each rows as server (server.id)}
            {#if stack}
              <MobileSwipeRow width={88} onhold={() => confirm(server)}>
                {#snippet actions()}<button
                    class="flex-1 bg-destructive text-destructive-foreground"
                    disabled={busy}
                    onclick={() => confirm(server)}
                  >
                    {$t('common.delete')}
                  </button>{/snippet}
                {@render row(server)}
              </MobileSwipeRow>
            {:else}{@render row(server)}{/if}
            <Item.Separator class="my-0 bg-foreground/6 dark:bg-foreground/7" />
          {/each}
        </Item.Group>
      {/if}
      <PresetGrid {saveSecret} servers={rows} {busy} {connect} {edit} />
      <p class="mt-4 flex gap-1.5 text-xs text-muted-foreground">
        <ShieldCheckIcon class="size-4 shrink-0" />{$t('mcp.privacy')}
      </p>
    {/if}
  </section>
{/if}

<AlertDialog.Root
  open={!!deleting}
  onOpenChange={(open) => {
    if (!open && !busy) {
      deleting = undefined
      flow.clearError()
    }
  }}
>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>{$t('mcp.delete')}</AlertDialog.Title>
      <AlertDialog.Description class="wrap-anywhere">
        {$t('mcp.confirm', { name: deleting?.name ?? '' })}
      </AlertDialog.Description>
    </AlertDialog.Header>
    {#if error}<p role="alert" class="text-destructive">{error}</p>{/if}
    <AlertDialog.Footer>
      <AlertDialog.Cancel disabled={busy}>{$t('common.cancel')}</AlertDialog.Cancel>
      <AlertDialog.Action
        variant="destructive"
        disabled={busy}
        onclick={(event) => {
          event.preventDefault()
          const server = deleting
          if (server) void mutate(() => device.api.deleteMcpServer(server.id))
        }}
      >
        {$t('common.delete')}
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>

{#if flow.pasteLogin}
  <PasteCallbackDialog login={flow.pasteLogin} submit={device.api.callbackMcpOAuth} dismiss={flow.dismiss} />
{/if}
{#if flow.deviceLogin}
  <DeviceLoginDialog login={flow.deviceLogin} poll={device.api.pollMcpDeviceLogin} dismiss={flow.dismiss} />
{/if}
