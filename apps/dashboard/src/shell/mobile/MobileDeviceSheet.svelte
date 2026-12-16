<script lang="ts">
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import StackIcon from 'phosphor-svelte/lib/StackIcon'
  import { t } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { useDashboardHost } from '../../device/hostContext'
  import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import { deviceStateLabel, deviceStateDotClass } from '../../components/devices/deviceState'
  import { navigate } from '$lib/navigation'
  let { open = $bindable(false), allDevices, onLayoutChange }: {
    open: boolean
    allDevices?: boolean
    onLayoutChange: (all: boolean) => void
  } = $props()
  function select(handle: string) {
    if (allDevices === undefined) return host.selectDevice(handle, { keepMobileTab: true })
    onLayoutChange(false)
    if (handle !== host.activeDevice?.handle)
      void navigate('/bots', { view: 'list' }, { scope: '/' + handle, deviceSwitch: true })
  }
  const host = useDashboardHost()
  const stack = useMobileStack()!
</script>

<Sheet.Root bind:open>
  <BottomSheet dismiss={() => open = false} aria-describedby={undefined}>
    <Sheet.Title class="py-3 font-semibold">{$t('devices.title')}</Sheet.Title>
    {#if allDevices !== undefined}
      <button class="mobile-row" aria-pressed={allDevices} onclick={() => stack.back(() => onLayoutChange(true))}>
        <StackIcon /><span class="flex-1 text-left">{$t('devices.all')}</span>
        <small>{$t('devices.count', { count: host.devices.length })}</small>
        {#if allDevices}<CheckIcon class="text-primary" />{/if}
      </button>
    {/if}
    {#each host.devices as device (device.id)}
      <button class="mobile-row" aria-pressed={!allDevices && device.handle === host.activeDevice?.handle}
        onclick={() => stack.back(() => select(device.handle))}>
        <DesktopIcon /><span class="min-w-0 flex-1 truncate text-left">{device.name}</span>
        <span class={['size-2 shrink-0 rounded-full',deviceStateDotClass[device.state]]}></span>
        <small>{$t(deviceStateLabel[device.state])}</small>
        {#if !allDevices && device.handle === host.activeDevice?.handle}<CheckIcon class="text-primary" />{/if}
      </button>
    {/each}
  </BottomSheet>
</Sheet.Root>
