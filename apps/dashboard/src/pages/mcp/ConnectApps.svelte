<script lang="ts">
  import type { AppEntry } from '$lib/attachmentBlocks'
  import type { McpNotifyTarget } from '../../api/types'
  import { indexServers } from './catalog'
  import { missingSecrets } from './model'
  import DeviceLoginDialog from './DeviceLoginDialog.svelte'
  import PasteCallbackDialog from './PasteCallbackDialog.svelte'
  import ServerCard from './ServerCard.svelte'
  import PresetGrid from './PresetGrid.svelte'
  import { useMcpConnections } from './connections.svelte'

  let { entries, origin }: { entries: AppEntry[]; origin: McpNotifyTarget } = $props()
  const flow = useMcpConnections({ origin: () => origin })
  const installed = $derived(indexServers(flow.rows))
</script>

{#if flow.servers.data}
  {#each entries as entry}
    {@const server = entry.custom ? flow.rows.find(row => row.id === entry.id) : installed.get(entry.id)}
    {#if entry.custom || (server && (!server.enabled || missingSecrets(server).length))}
      {#key server?.updated_at}
        <ServerCard {server} {entry} busy={flow.busy} connect={flow.connect}
          enable={() => server && flow.enableServer(server)}
          save={(values, enable) => flow.fillSecrets(server!, values, enable)} />
      {/key}
    {:else}
      <PresetGrid entries={[entry]} servers={flow.rows} busy={flow.busy} connect={flow.connect} saveSecret={flow.saveSecret} />
    {/if}
  {/each}
{/if}
{#if flow.error || flow.servers.error}
  <p class="text-sm text-destructive" role="alert">{flow.error || flow.servers.error?.message}</p>
{/if}
{#if flow.pasteLogin}
  <PasteCallbackDialog login={flow.pasteLogin} submit={flow.callback} dismiss={flow.dismiss} />
{/if}
{#if flow.deviceLogin}
  <DeviceLoginDialog login={flow.deviceLogin} poll={flow.poll} dismiss={flow.dismiss} />
{/if}
