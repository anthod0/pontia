<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { Button } from '$lib/components/ui/button/index.js'
  import { useDeviceRuntime } from '../device/context'
  import FirstBotSetup from './FirstBotSetup.svelte'
  import BotChatSkeleton from '../components/bots/BotChatSkeleton.svelte'
  import MobileBotChatSkeleton from '../views/mobile/bots/MobileBotChatSkeleton.svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'

  let { routeScope, deviceSwitch }: { routeScope?: string; deviceSwitch?: boolean } = $props()
  const device = useDeviceRuntime()
  const bots = createQuery(
    () => ({ queryKey: ['bots'], queryFn: ({ signal }) => device.api.listBots(signal) }),
    () => device.queryClient,
  )

  $effect(() => {
    const first = bots.data?.[0]
    if (first) void navigate(`/bots/${encodeURIComponent(first.bot_id)}`, undefined, { scope: routeScope, replaceState: true, deviceSwitch })
  })
</script>

{#if !bots.isError && (bots.isPending || bots.data?.length)}
  <!-- The page opens the first Bot's chat, so it loads in that layout. -->
  {#if isMobileShell()}<MobileBotChatSkeleton />{:else}<BotChatSkeleton />{/if}
{:else}
<section class="mx-auto flex min-h-[calc(100svh-5.5rem)] max-w-md flex-col justify-center gap-6 py-8 md:min-h-[calc(100svh-6.5rem)]">
  {#if bots.isError}
    <ErrorToast message={bots.error} />
    <Button variant="outline" onclick={() => void bots.refetch()}>{$t('common.retry')}</Button>
  {:else}
    <FirstBotSetup {routeScope} onsaved={bot => device.queryClient.setQueryData(['bots'], [bot])} />
  {/if}
</section>
{/if}
