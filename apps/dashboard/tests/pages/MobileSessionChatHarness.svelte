<script lang="ts">
  import { page } from '$app/state'
  import { untrack } from 'svelte'
  import { createSessionChat } from '../../src/features/sessions/sessionChat.svelte'
  import { provideDashboardHost } from '../../src/device/hostContext'
  import { createLocalHost } from '../../src/modes/local/host.svelte'
  import { provideSessionPanel } from '../../src/components/chat/sessionPanel/sessionPanelContext.svelte'
  import { provideMobileHeader } from '../../src/shell/mobile/header'
  import { provideMobileStack } from '$lib/mobile/overlayStack.svelte'
  import MobileOverlayHost from '../../src/shell/mobile/MobileOverlayHost.svelte'
  import MobileSessionChat from '../../src/views/mobile/sessions/MobileSessionChat.svelte'
  import { testDevice } from '../deviceFixture'

  let { sessionId }: { sessionId: string } = $props()
  provideDashboardHost(createLocalHost(() => testDevice))
  provideSessionPanel()
  const { title, action } = provideMobileHeader(() => {})
  const stack = provideMobileStack()
  const chat = createSessionChat(() => untrack(() => sessionId))
  $effect(() => {
    const id = page.state.mobileLayer
    untrack(() => stack.reconcile(id))
  })
</script>

{@render $title?.()}{@render $action?.()}
<MobileSessionChat {chat} />
<MobileOverlayHost {stack} />
