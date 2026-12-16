<script lang="ts">
  import * as Sidebar from '../../../src/lib/components/ui/sidebar/index.js'
  import AppSidebar from '../../../src/components/layout/AppSidebar.svelte'

  let { deviceHandle, showDeviceNavigation = true }: { deviceHandle?: string; showDeviceNavigation?: boolean } = $props()
</script>

<Sidebar.Provider>
  <AppSidebar {deviceHandle} {showDeviceNavigation} />
</Sidebar.Provider>
