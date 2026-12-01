<script lang="ts">
  import { page } from '$app/state';
  import { rememberLastPage } from '$lib/lastPage';
  import { dashboardRelativePath } from '$lib/navigation';
  import { useDeviceRuntime } from '../../../../device/context';
  import SessionChatPage from '../../../../pages/SessionChatPage.svelte';

  const device = useDeviceRuntime();
  $effect(() => {
    const id = page.params.sessionId!
    if (dashboardRelativePath(page.url.pathname) === `/chat/${encodeURIComponent(id)}`) {
      rememberLastPage(device.id, { kind: 'chat', id, search: page.url.search })
    }
  });
</script>

{#key page.params.sessionId}
  <SessionChatPage routeSessionId={page.params.sessionId} />
{/key}
