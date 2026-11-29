<script lang="ts">
  import MobileDevicePage from '../../src/views/mobile/settings/MobileDevicePage.svelte'
  import { provideDashboardHost, type HostDeviceUpdate } from '../../src/device/hostContext'
  import { createLocalHost } from '../../src/modes/local/host.svelte'
  import { provideMobileHeader } from '../../src/shell/mobile/header'
  import { testDevice } from '../deviceFixture'

  let { update }: { update?: HostDeviceUpdate } = $props()
  const local = createLocalHost(() => testDevice)
  provideMobileHeader(() => {})
  provideDashboardHost({
    ...local, mode: import.meta.env.VITE_DASHBOARD_MODE,
    get activeDevice() { return { ...local.devices[0], update, runtime: null } },
  })
</script>

<MobileDevicePage />
