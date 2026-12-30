<script lang="ts">
  import DesktopFrame from '../../../src/shell/desktop/DesktopFrame.svelte'
  import SessionChatPage from '../../../src/pages/SessionChatPage.svelte'
  import { provideSessionPanel } from '../../../src/components/chat/sessionPanel/sessionPanelContext.svelte'

  provideSessionPanel()
</script>

<DesktopFrame>
  {#snippet sidebar()}{/snippet}
  {#snippet topbar()}{/snippet}
  <SessionChatPage routeSessionId="session-1" />
</DesktopFrame>
