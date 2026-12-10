<script lang="ts">
  import { t } from '$lib/i18n';
  import ArrowsLeftRightIcon from 'phosphor-svelte/lib/ArrowsLeftRightIcon'
  import CaretUpDownIcon from 'phosphor-svelte/lib/CaretUpDownIcon'
  import StackIcon from 'phosphor-svelte/lib/StackIcon'
  import { Badge } from '$lib/components/ui/badge'
  import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js'
  import * as Sidebar from '$lib/components/ui/sidebar/index.js'
  import { shortcuts } from '$lib/shortcuts/store.svelte'
  import type { HostDevice } from '../../device/hostContext'
  import { deviceStateDotClass, deviceStateLabel } from '../../components/devices/deviceState'

  let { devices, selected, previous, multi = false, modes = false, onAll, onSelect }: {
    multi?: boolean
    onAll?: () => void
    modes?: boolean
    devices: HostDevice[]
    selected: HostDevice | null
    previous: HostDevice | null
    onSelect: (handle: string) => void
  } = $props()
  const states: HostDevice['state'][] = ['online', 'connecting', 'offline', 'sign_in_required']
  const summary = $derived(states.flatMap(state => {
    const count = devices.filter(device => device.state === state).length
    return count ? [count + ' ' + $t(deviceStateLabel[state])] : []
  }).join(' · '))
</script>

<Sidebar.Group class="shrink-0 pb-0 group-data-[collapsible=icon]:hidden">
  <Sidebar.Menu>
    <Sidebar.MenuItem>
      <DropdownMenu.Root>
        <Sidebar.MenuButton class="text-13" aria-label={$t(multi ? 'devices.all' : 'devices.sidebarDevice')} title={multi ? $t('devices.allSummary', {summary}) : selected ? $t(deviceStateLabel[selected.state]) : undefined}>
          {#snippet child({ props })}
            <DropdownMenu.Trigger {...props}>
              {#if multi}<StackIcon class="text-sidebar-foreground/60" /><span class="font-medium">{$t('devices.all')}</span>{:else}
              <DesktopIcon class="text-sidebar-foreground/60" />
              <span class="min-w-0 truncate font-medium">{selected?.name ?? $t('devices.noDevice')}</span>
              {#if selected}
                <span class={['size-1.5 shrink-0 rounded-full', deviceStateDotClass[selected.state]]} aria-label={$t(deviceStateLabel[selected.state])}></span>
              {/if}
              {/if}
              <span class="flex-1"></span>
              <CaretUpDownIcon class="text-sidebar-foreground/60" />
            </DropdownMenu.Trigger>
          {/snippet}
        </Sidebar.MenuButton>
        <DropdownMenu.Content aria-label={$t('devices.title')} align="start" class="w-(--bits-dropdown-menu-anchor-width) min-w-56">
          <DropdownMenu.Label class="pl-7">{$t('devices.title')}</DropdownMenu.Label>
          <DropdownMenu.RadioGroup value={multi ? 'all' : selected?.handle ?? ''} onValueChange={value => value === 'all' ? onAll?.() : onSelect(value)}>
            {#if modes}
              <DropdownMenu.RadioItem value="all" class="pr-2 pl-7 *:data-[slot=dropdown-menu-radio-item-indicator]:right-auto *:data-[slot=dropdown-menu-radio-item-indicator]:left-2">
                <span class="flex-1">{$t('devices.all')}</span><span class="text-xs text-muted-foreground">{$t('devices.count', {count: devices.length})}</span>
              </DropdownMenu.RadioItem>
              <DropdownMenu.Separator />
            {/if}
            {#each devices as device (device.handle)}
              <DropdownMenu.RadioItem value={device.handle} class="pr-2 pl-7 *:data-[slot=dropdown-menu-radio-item-indicator]:right-auto *:data-[slot=dropdown-menu-radio-item-indicator]:left-2">
                <span class="min-w-0 flex-1 truncate">{device.name}</span>
                {#if multi && device.handle === selected?.handle}<Badge variant="outline">{$t('devices.currentPage')}</Badge>{:else}<span class="shrink-0 text-xs text-muted-foreground">{$t(deviceStateLabel[device.state])}</span>{/if}
              </DropdownMenu.RadioItem>
            {/each}
          </DropdownMenu.RadioGroup>
        </DropdownMenu.Content>
      </DropdownMenu.Root>
      {#if previous && !multi}
        <Sidebar.MenuAction
          aria-label={$t('devices.switchBack', { name: previous.name })}
          title={shortcuts.label('previousDevice') ? $t('devices.switchBackTitle', { name: previous.name, state: $t(deviceStateLabel[previous.state]), keys: shortcuts.label('previousDevice') }) : $t('devices.switchBack', { name: previous.name })}
          onclick={() => onSelect(previous.handle)}
        >
          <ArrowsLeftRightIcon />
        </Sidebar.MenuAction>
      {/if}
    </Sidebar.MenuItem>
  </Sidebar.Menu>
</Sidebar.Group>
