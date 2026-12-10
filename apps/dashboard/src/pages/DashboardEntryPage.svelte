<script lang="ts">
  import { page as route } from '$app/state'
  import { onMount, untrack } from 'svelte'
  import { dashboardRelativePath, navigate } from '$lib/navigation'
  import { endReturnToLastPage, lastPagePath, takeLastPage } from '$lib/lastPage'
  import SessionConversationSkeleton from '$lib/components/session-chat/SessionConversationSkeleton.svelte'
  import BotChatSkeleton from '../components/bots/BotChatSkeleton.svelte'
  import MobileBotChatSkeleton from '../views/mobile/bots/MobileBotChatSkeleton.svelte'
  import { useDeviceRuntime } from '../device/context'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import BotEntryPage from './BotEntryPage.svelte'

  let { routeScope }: { routeScope?: string } = $props()
  const device = useDeviceRuntime()
  let restoring = $state(takeLastPage(device.id))
  const deviceSwitch = untrack(() => route.state.deviceSwitch)
  const navigation = $derived({ scope: routeScope, replaceState: true, deviceSwitch })

  onMount(() => {
    if (!restoring) return
    let disposed = false
    const page = restoring
    if (page.kind === 'bot') {
      // The Bot chat opens at once, before the device answers; a Bot deleted since then is forgotten afterwards.
      const openedPath = `/bots/${encodeURIComponent(page.id)}`
      endReturnToLastPage()
      void navigate(`${openedPath}${page.search ?? ''}`, undefined, navigation)
      void lastPagePath(device, page).then(path => {
        if (!path && dashboardRelativePath() === openedPath) void navigate('/', undefined, navigation)
      })
      return
    }
    void lastPagePath(device, page).then(path => {
      if (disposed) return
      endReturnToLastPage()
      if (path) void navigate(path, undefined, navigation)
      else restoring = null
    })
    return () => { disposed = true }
  })
</script>

{#if restoring?.kind === 'chat'}
  <div class="mx-auto w-full max-w-[760px]"><SessionConversationSkeleton class="min-h-80" /></div>
{:else if restoring?.kind === 'bot'}
  {#if isMobileShell()}<MobileBotChatSkeleton />{:else}<BotChatSkeleton />{/if}
{:else}
  <BotEntryPage {routeScope} {deviceSwitch} />
{/if}
