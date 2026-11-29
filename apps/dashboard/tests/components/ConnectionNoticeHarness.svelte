<script lang="ts">
  import { untrack } from 'svelte'
  import { provideDashboardHost, type DashboardHost } from '../../src/device/hostContext'
  import ConnectionNotice from '../../src/components/layout/ConnectionNotice.svelte'
  let { host }: { host: DashboardHost } = $props()
  provideDashboardHost(untrack(() => host))
</script>

<ConnectionNotice />
