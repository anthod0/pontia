<script lang="ts">
  import { untrack } from 'svelte'
  import { provideDashboardHost, type DashboardHost } from '../../src/device/hostContext'
  import MobileConnectionNotice from '../../src/shell/mobile/MobileConnectionNotice.svelte'
  let { host }: { host: DashboardHost } = $props()
  provideDashboardHost(untrack(() => host))
</script>

<MobileConnectionNotice />
