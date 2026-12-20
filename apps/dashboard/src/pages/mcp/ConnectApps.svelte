<script lang="ts">
  import type { AppEntry } from '$lib/attachmentBlocks'
  import type { McpNotifyTarget } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import DeviceLoginDialog from './DeviceLoginDialog.svelte'
  import PasteCallbackDialog from './PasteCallbackDialog.svelte'
  import ServerCard from './ServerCard.svelte'
  import PresetGrid from './PresetGrid.svelte'
  import { useMcpConnections } from './connections.svelte'

  let { entries, origin }: { entries: AppEntry[]; origin: McpNotifyTarget } = $props()
  const device = useDeviceRuntime()
  const flow = useMcpConnections({ origin: () => origin })
</script>

{#if flow.servers.data}
  {#each entries as entry}
    {#if entry.custom}
      {@const server = flow.rows.find(row => row.id === entry.id)}
      {#key server?.updated_at}
        <ServerCard {server} {entry} busy={flow.busy} connect={flow.connect}
          enable={() => flow.mutate(() => device.api.setMcpServerEnabled(entry.id, true, origin, server?.updated_at))}
          save={async (values, enable) => {
            if (!server) return flow.error
            const version = server.updated_at
            await flow.mutate(() => device.api.fillMcpSecrets(entry.id, {
              ...values, enable, expected_updated_at: version, notify_target: enable ? origin : undefined
            }))
            const error = flow.error
            if (server?.updated_at === version) flow.clearError()
            return error
          }} />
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
  <PasteCallbackDialog login={flow.pasteLogin} submit={device.api.callbackMcpOAuth} dismiss={flow.dismiss} />
{/if}
{#if flow.deviceLogin}
  <DeviceLoginDialog login={flow.deviceLogin} poll={device.api.pollMcpDeviceLogin} dismiss={flow.dismiss} />
{/if}
