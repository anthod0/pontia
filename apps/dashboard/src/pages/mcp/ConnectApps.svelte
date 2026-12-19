<script lang="ts">
  import type { AppEntry } from '$lib/attachmentBlocks'
  import type { McpNotifyTarget } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import DeviceLoginDialog from './DeviceLoginDialog.svelte'
  import PasteCallbackDialog from './PasteCallbackDialog.svelte'
  import PresetGrid from './PresetGrid.svelte'
  import { useMcpConnections } from './connections.svelte'

  let { entries, origin }: { entries: AppEntry[]; origin: McpNotifyTarget } = $props()
  const device = useDeviceRuntime()
  const flow = useMcpConnections({ origin: () => origin })
</script>

{#if flow.servers.data}
  <PresetGrid {entries} servers={flow.rows} busy={flow.busy} connect={flow.connect} saveSecret={flow.saveSecret} />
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
