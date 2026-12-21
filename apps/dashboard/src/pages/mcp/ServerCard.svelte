<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import type { AppEntry } from '$lib/attachmentBlocks'
  import type { McpSecrets, McpServerView } from '../../api/types'
  import { devicePreset } from './catalog'
  import { isConnected, missingSecrets } from './model'
  import LoginChoices from './LoginChoices.svelte'
  import ServerSecretsDialog from './ServerSecretsDialog.svelte'

  let { server, entry, busy, connect, enable, save }: {
    server?: McpServerView
    entry: AppEntry
    busy: boolean
    connect: (id:string,loopback?:boolean) => void
    enable: () => void
    save: (values:McpSecrets,enable:boolean) => Promise<string>
  } = $props()

  let editing = $state(false)
  const slots = $derived(server ? missingSecrets(server) : [])
  const login = $derived(server?.auth_mode === 'oauth' && !isConnected(server.oauth?.status))
</script>

{#if server}
  {@const id = server.id}
  <div class="grid w-full min-w-0 max-w-md gap-2 rounded-panel border bg-card p-4 text-card-foreground [overflow-wrap:anywhere]">
    <div class="flex flex-wrap items-center gap-2">
      <span class="text-sm font-semibold">{server.name}</span>
      <Badge variant="outline">{server.transport === 'stdio' ? 'stdio' : server.transport.toUpperCase()}</Badge>
      {#if server.auth_mode === 'oauth'}<Badge variant="secondary">OAuth</Badge>{/if}
    </div>
    {#if entry.note}<p class="text-sm text-muted-foreground">{entry.note}</p>{/if}
    <code class="rounded-item bg-muted px-2 py-1.5 text-xs whitespace-pre-wrap">{server.url ?? [server.command,...(server.args ?? [])].join(' ')}</code>
    {#each ['env', 'headers'] as group}
      {#each Object.entries(group === 'env' ? server.env ?? {} : server.headers ?? {}) as [name, field]}
        {#if field.kind === 'plain'}
          <code class="text-xs whitespace-pre-wrap">{$t(group === 'env' ? 'mcp.env' : 'mcp.headers')} · {name}={field.value}</code>
        {/if}
      {/each}
    {/each}
    {#if server.workspace_ids}
      <p class="text-xs">{$t('mcp.workspaces')} · {server.workspace_ids.join(', ') || $t('mcp.noWorkspaces')}</p>
    {/if}
    {#if server.clients}
      <p class="text-xs">{$t('mcp.clients')} · {server.clients.join(', ') || $t('mcp.noClients')}</p>
    {/if}
    <div class="mt-1 flex flex-wrap items-center gap-2">
      {#if slots.length}
        <Button size="sm" disabled={busy} onclick={() => editing = true}>{$t('mcp.fillSecrets')}</Button>
      {:else if login && devicePreset(server)}
        <Button size="sm" disabled={busy} onclick={() => connect(id)}>{$t('mcp.login')}</Button>
      {:else if login && !server.preset_id}
        {#if !server.enabled}<span class="w-full text-sm">{$t('mcp.loginEnable')}</span>{/if}
        <LoginChoices {busy} login={(loopback) => connect(id, loopback)} />
      {:else if login}
        <Button size="sm" disabled={busy} onclick={() => connect(id)}>{$t(server.enabled ? 'mcp.relogin' : 'mcp.loginEnable')}</Button>
        <Button size="sm" variant="link" disabled={busy} onclick={() => connect(id,false)}>{$t('mcp.autoLogin')}</Button>
      {:else if !server.enabled}
        <Button size="sm" disabled={busy} onclick={enable}>{$t('mcp.confirmEnable')}</Button>
      {:else}
        <Badge variant="secondary">{$t('mcp.presetConnected')}</Badge>
      {/if}
    </div>
  </div>
  {#if editing}
    <ServerSecretsDialog name={server.name} {slots} {busy} enable={!login} {save} dismiss={() => editing=false} />
  {/if}
{:else}
  <div class="w-full max-w-md rounded-panel border bg-muted p-3 text-sm text-muted-foreground">{entry.note ?? entry.id} · {$t('mcp.removed')}</div>
{/if}
