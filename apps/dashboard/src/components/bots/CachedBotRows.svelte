<script lang="ts">
  import { navigate } from '$lib/navigation'
  import { t } from '$lib/i18n'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { useDeviceRuntime } from '../../device/context'
  import { createBotList } from '../../features/bots/botDirectory.svelte'
  import BotAvatar from './BotAvatar.svelte'

  let { scope, mobile = false, connecting }: { scope: string; mobile?: boolean; connecting: boolean } = $props()
  const device = useDeviceRuntime()
  const list = createBotList(device, () => false)
  const bots = $derived(list.data && device.botOrder.sorted(list.data))
</script>

{#each bots ?? [] as bot (bot.bot_id)}
  <button
    onclick={() => void navigate('/bots/' + encodeURIComponent(bot.bot_id), undefined, { scope, preserveSidePanel: !mobile })}
    class={['flex w-full items-center text-left hover:bg-muted', mobile
      ? 'min-h-[68px] gap-3 font-semibold border-b last:border-0'
      : 'min-h-12 gap-2.5 px-4 text-sm font-medium group-data-[collapsible=icon]:px-3']}>
    <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class={mobile ? 'size-11' : 'size-7 group-data-[collapsible=icon]:size-6'} />
    <span class="truncate group-data-[collapsible=icon]:sr-only">{bot.name}</span>
  </button>
{:else}
  {#if connecting && !mobile}<Sidebar.MenuSkeleton role="status" aria-label={$t('common.loading')} />{/if}
{/each}
