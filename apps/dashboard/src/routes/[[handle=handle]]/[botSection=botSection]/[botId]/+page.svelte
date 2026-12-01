<script lang="ts">
  import { page } from '$app/state'
  import { rememberLastPage } from '$lib/lastPage'
  import { dashboardRelativePath } from '$lib/navigation'
  import { useDeviceRuntime } from '../../../../device/context'
  import BotChatPage from '../../../../pages/BotChatPage.svelte'

  const device = useDeviceRuntime()
  $effect(() => {
    const id = page.params.botId!
    if (dashboardRelativePath(page.url.pathname) === `/bots/${encodeURIComponent(id)}`) {
      rememberLastPage(device.id, { kind: 'bot', id, search: page.url.search })
    }
  })
</script>

{#key page.params.botId}
  <BotChatPage botId={page.params.botId!} />
{/key}
