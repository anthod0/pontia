<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import { Switch } from '$lib/components/ui/switch'
  import * as Item from '$lib/components/ui/item'
  import DeviceLoginDialog from '../../../pages/mcp/DeviceLoginDialog.svelte'
  import { devicePreset } from '../../../pages/mcp/catalog'
  import PresetGrid from '../../../pages/mcp/PresetGrid.svelte'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import MobileSwipeRow from '$lib/mobile/MobileSwipeRow.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { useMobileHeader } from '../../../shell/mobile/header'
  import { useDeviceRuntime } from '../../../device/context'
  import { ApiError } from '../../../api/errors'
  import type { McpDeviceLogin, McpServerView, McpServerInput } from '../../../api/types'
  import { useDashboardHost } from '../../../device/hostContext'
  import { oauthChannel, startLogin } from '../../../pages/mcp/oauth'
  import OAuthStatus from '../../../pages/mcp/OAuthStatus.svelte'
  import Editor from '../../../pages/mcp/Editor.svelte'
  import { clientScope, isConnected } from '../../../pages/mcp/model'
  import KeyIcon from 'phosphor-svelte/lib/KeyIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import ShieldCheckIcon from 'phosphor-svelte/lib/ShieldCheckIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'

  const host = useDashboardHost()
  const device = useDeviceRuntime()
  const stack = useMobileStack()
  const header = stack && useMobileHeader()
  const servers = createQuery(
    () => ({
      queryKey: ['mcp-servers', device.id],
      queryFn: ({ signal }) => device.api.listMcpServers(signal)
    }),
    () => device.queryClient
  )
  const clients = createQuery(
    () => ({
      queryKey: ['agent-clients'],
      queryFn: () => device.api.listAgentClients()
    }),
    () => device.queryClient
  )
  const rows = $derived(servers.data?.mcp_servers ?? [])
  const spaces = device.workspaceQueries.createWorkspacesQuery()
  const workspaces = $derived(spaces.data?.filter((w) => w.state === 'active') ?? [])
  let editing = $state.raw<McpServerView | 'new'>()
  let deleting = $state.raw<McpServerView>()
  let busy = $state(false)
  let error = $state('')
  let editorId = ''
  $effect(() => {
    header?.action.set(add)
    return () => header?.action.set(null)
  })

  function edit(server?: McpServerView) {
    error = ''
    editing = server ?? 'new'
    if (stack)
      editorId = stack.open({
        title: server ? $t('mcp.edit', { name: server.name }) : $t('mcp.add'),
        content: editor,
        dismiss: () => {
          editing = undefined
          error = ''
        }
      })
  }
  function close() {
    if (stack) stack.release(editorId)
    else editing = undefined
    error = ''
  }
  function confirm(server: McpServerView) {
    error = ''
    deleting = server
  }
  async function mutate(request: () => Promise<unknown>, keepOpen = false) {
    if (busy) return
    busy = true
    error = ''
    try {
      await request()
      deleting = undefined
      if (editing && !keepOpen) close()
      await servers.refetch()
    } catch (e) {
      error =
        e instanceof ApiError && e.code === 'mcp_scope_conflict'
          ? $t('mcp.conflict')
          : e instanceof Error
            ? e.message
            : String(e)
    } finally {
      busy = false
    }
  }
  $effect(() => {
    if (typeof BroadcastChannel === 'undefined') return
    const channel = new BroadcastChannel(oauthChannel)
    channel.onmessage = ({ data }) => {
      if (data === device.id) void servers.refetch()
    }
    return () => channel.close()
  })

  let deviceLogin = $state.raw<McpDeviceLogin & { id: string, name: string }>()
  async function authorize(server: McpServerView | McpServerInput, target: string | (() => Promise<string>)) {
    const preset = devicePreset(server)
    if (!preset) return startLogin(host, device, target)
    const id = typeof target === 'string' ? target : await target()
    deviceLogin = { id, name: preset.title, ...await device.api.startMcpDeviceLogin(id) }
  }
  async function saveSecret(input: McpServerInput) {
    await mutate(() => device.api.createMcpServer(input))
    const message = error
    error = ''
    return message
  }
  function connect(target: McpServerInput | string) {
    if (typeof target === 'string') {
      const server = rows.find(row => row.id === target)
      if (server) void mutate(() => authorize(server, target))
      return
    }
    if (target.auth_mode === 'none') return void mutate(() => device.api.createMcpServer(target))
    void mutate(() => authorize(target, async () => {
      const { mcp_server } = await device.api.createMcpServer(target)
      void servers.refetch()
      return mcp_server.id
    }))
  }
  function save(body: McpServerInput, signIn: boolean) {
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
    }))
  }
  function refresh() {
    if (!document.hidden) void servers.refetch({ cancelRefetch: false })
  }
  function logout(server: McpServerView) {
    void mutate(async () => {
      const { mcp_server } = await device.api.logoutMcpOAuth(server.id)
      editing = mcp_server
    }, true)
  }
  function workspaceName(id: string) {
    const space = workspaces.find((w) => w.workspace_id === id)
    return space?.name ?? space?.display_path ?? id
  }
</script>

<svelte:window onfocus={refresh} />
<svelte:document onvisibilitychange={refresh} />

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
      login={() => server && connect(server.id)}
      logout={() => server && logout(server)}
      cancel={close}
      remove={() => server && confirm(server)}
    />
  {/if}
{/snippet}

{#snippet row(server: McpServerView)}
  {@const secrets = [...Object.values(server.env), ...Object.values(server.headers)].filter((v) => v.kind === 'secret')}
  {@const missing = secrets.filter((v) => !v.is_set).length}
  {@const unbound = server.workspace_ids?.length === 0}
  {@const scope = clientScope(clients.data ?? [], server.clients, $t)}
  <Item.Root class={stack ? 'flex-nowrap rounded-none bg-surface px-0 py-3' : 'flex-nowrap rounded-none px-0 py-3'}>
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
    </Item.Content>
    <Item.Actions>
      {#if server.auth_mode === 'oauth' && !isConnected(server.oauth?.status)}
        <Button variant="outline" size="sm" disabled={busy} onclick={() => connect(server.id)}>
          {$t(server.oauth?.status === 'unauthenticated' ? 'mcp.login' : 'mcp.relogin')}
        </Button>
      {/if}
      <Switch
        aria-label={server.name}
        disabled={busy || unbound}
        bind:checked={
          () => server.enabled, (enabled) => void mutate(() => device.api.setMcpServerEnabled(server.id, enabled))
        }
      />
      {#if !stack}
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={$t('mcp.edit', { name: server.name })}
          disabled={busy}
          onclick={() => edit(server)}
        >
          <PencilSimpleIcon />
        </Button>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={$t('mcp.delete')}
          disabled={busy}
          onclick={() => confirm(server)}
        >
          <TrashIcon />
        </Button>
      {/if}
    </Item.Actions>
  </Item.Root>
{/snippet}

{#if editing && !stack}
  {@render editor()}
{:else}
  <section class="mx-auto w-full max-w-4xl">
    {#if !stack}<h1 class="mb-5 text-2xl font-semibold">{$t('mcp.title')}</h1>{/if}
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
      <div class="mb-5 flex items-center justify-between gap-4">
        <p class="text-sm text-muted-foreground">{$t('mcp.intro')}</p>
        {#if !stack}{@render add()}{/if}
      </div>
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
      error = ''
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

{#if deviceLogin}
  <DeviceLoginDialog login={deviceLogin} poll={device.api.pollMcpDeviceLogin} dismiss={() => {
    deviceLogin = undefined
    void servers.refetch()
  }} />
{/if}
