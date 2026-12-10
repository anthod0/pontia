<script lang="ts">
  import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import { Badge } from '$lib/components/ui/badge'
  import { t } from '$lib/i18n'
  import { useDashboardHost } from '../../device/hostContext'
  import DeviceProvider from '../../device/DeviceProvider.svelte'
  import { deviceStateDotClass, deviceStateLabel } from '../../components/devices/deviceState'
  import DevicePendingSessions from './DevicePendingSessions.svelte'
  import type { SidebarLayout } from './sidebarLayout.svelte'
  let { layout, rail }: {layout: SidebarLayout; rail: boolean} = $props()
  const host = useDashboardHost()
  const device = $derived(layout.sessionDevice)
  const other = $derived(device?.handle !== host.activeDevice?.handle)
  let open = $state(false)
</script>
{#if device}
  {@const label = $t('devices.sessionDevice', {name:device.name})}
  <DropdownMenu.Root bind:open>
    <Tooltip.Root>
      <Tooltip.Trigger>
        {#snippet child({props})}
          <DropdownMenu.Trigger {...props} aria-label={other ? label + ' · ' + $t('devices.otherPage') : label}
            class={['relative mr-1 inline-grid shrink-0 place-items-center rounded-full text-muted-foreground hover:bg-sidebar-accent', rail ? 'size-8' : 'size-6', other && 'bg-primary/15 text-primary',open && 'bg-muted text-heading',open && other && 'inset-ring-[1.5px] inset-ring-primary']}>
            <DesktopIcon size={rail ? 18 : 15}/>
            {#if device.state !== 'online'}<span class={['absolute right-0.5 bottom-0.5 size-1.5 rounded-full', deviceStateDotClass[device.state]]}></span>{/if}
          </DropdownMenu.Trigger>
        {/snippet}
      </Tooltip.Trigger><Tooltip.Content>{label}</Tooltip.Content>
    </Tooltip.Root>
    <DropdownMenu.Content align="start" side={rail ? 'right' : 'bottom'} class="w-[264px]">
      <DropdownMenu.Label>{$t('devices.sessionPicker')}</DropdownMenu.Label>
      <DropdownMenu.RadioGroup value={device.handle} onValueChange={handle => layout.selectSessions(handle)}>
        {#each host.devices as target (target.handle)}
          <DropdownMenu.RadioItem value={target.handle} class="pl-7 pr-2 *:data-[slot=dropdown-menu-radio-item-indicator]:right-auto *:data-[slot=dropdown-menu-radio-item-indicator]:left-2">
            <span class={['size-1.5 shrink-0 rounded-full',deviceStateDotClass[target.state]]} aria-label={$t(deviceStateLabel[target.state])}></span>
            <span class="truncate">{target.name}</span>
            {#if target.handle === host.activeDevice?.handle}<Badge variant="outline" class="shrink-0 text-[10px]">{$t('devices.currentPage')}</Badge>{/if}
            <span class="flex-1"></span>
            {#if target.state === 'online' && target.runtime}
              {#key target.runtime}<DeviceProvider device={target.runtime}><DevicePendingSessions/></DeviceProvider>{/key}
            {:else}<span class="text-xs text-muted-foreground">{$t(deviceStateLabel[target.state])}</span>{/if}
          </DropdownMenu.RadioItem>
        {/each}
      </DropdownMenu.RadioGroup>
    </DropdownMenu.Content>
  </DropdownMenu.Root>
{/if}
