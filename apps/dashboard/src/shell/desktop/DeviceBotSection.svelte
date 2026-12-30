<script lang="ts">
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { navigate } from '$lib/navigation'
  import { t } from '$lib/i18n'
  import { useDashboardHost, type HostDevice } from '../../device/hostContext'
  import CachedBotRows from '../../components/bots/CachedBotRows.svelte'
  import DeviceProvider from '../../device/DeviceProvider.svelte'
  import DeviceBotList from '../../components/bots/DeviceBotList.svelte'
  import DeviceSectionLabel from './DeviceSectionLabel.svelte'
  let { device, collapsedBot = $bindable() }: {device: HostDevice; collapsedBot?: string} = $props()
  let list = $state<DeviceBotList>()
  const host = useDashboardHost()
  const go = (path: string) => navigate(path, undefined, { scope: '/' + device.handle })
</script>
<section data-current-device={device.handle === host.activeDevice?.handle || undefined} aria-label={device.name} class="mt-1.5 motion-safe:starting:opacity-0 motion-safe:transition-opacity motion-safe:duration-150">
  <DeviceSectionLabel {device} current={device.handle === host.activeDevice?.handle}>
    {#snippet actions()}
      {#if device.state === 'online'}
        <button class="grid size-5 place-items-center rounded-full hover:bg-muted" aria-label={$t('bots.create')} onclick={() => list?.createBot()}><PlusIcon size={14}/></button>
      {:else if device.state !== 'connecting'}
        <button class="text-xs text-primary" onclick={() => host.retryDevice(device.handle)}>{$t('devices.retryConnection')}</button>
      {/if}
      <DropdownMenu.Root>
        <DropdownMenu.Trigger class="grid size-5 place-items-center rounded-full hover:bg-muted" aria-label={device.name}><DotsThreeVerticalIcon size={16}/></DropdownMenu.Trigger>
        <DropdownMenu.Content align="end">
          <DropdownMenu.Item onSelect={() => go('/settings/common')}>{$t('settings.title')}</DropdownMenu.Item>
          <DropdownMenu.Item onSelect={() => go('/schedules')}>{$t('schedule.title')}</DropdownMenu.Item>
          <DropdownMenu.Item onSelect={() => go('/bots')}>{$t('bots.title')}</DropdownMenu.Item>
          <DropdownMenu.Item onSelect={() => go('/sessions')}>{$t('sessions.title')}</DropdownMenu.Item>
        </DropdownMenu.Content>
      </DropdownMenu.Root>
    {/snippet}
  </DeviceSectionLabel>
  {#if device.runtime}
    {#key device.runtime}
      <DeviceProvider device={device.runtime}>
        {#if device.state === 'online'}
          <DeviceBotList grouped bind:collapsedBot handle={device.handle} bind:this={list}/>
        {:else}
          <CachedBotRows scope={'/' + device.handle} connecting={device.state === 'connecting'} />
        {/if}
      </DeviceProvider>
    {/key}
  {:else if device.state === 'connecting'}<Sidebar.MenuSkeleton />{/if}
</section>
