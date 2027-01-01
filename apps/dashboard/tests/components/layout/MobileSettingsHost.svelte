<script lang="ts">
  import type { Component } from 'svelte'
  import MobileFrame from '../../../src/shell/mobile/MobileFrame.svelte'
  import { provideSessionPanel } from "../../../src/components/chat/sessionPanel/sessionPanelContext.svelte"
  import { provideDashboardHost } from '../../../src/device/hostContext'
  import { createLocalHost } from '../../../src/modes/local/host.svelte'
  import { testDevice } from '../../deviceFixture'
  let { page: Page, device }: {page: Component; device?: typeof testDevice} = $props()
  provideSessionPanel()
  provideDashboardHost(createLocalHost(() => testDevice))
</script>
<MobileFrame {device}><Page /></MobileFrame>
