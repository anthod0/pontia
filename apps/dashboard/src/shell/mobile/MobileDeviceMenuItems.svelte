<script lang="ts">
  import ArrowUUpLeftIcon from 'phosphor-svelte/lib/ArrowUUpLeftIcon'
  import DevicesIcon from 'phosphor-svelte/lib/DevicesIcon'
  import { t, type MessageKey } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { deviceStateLabel } from '../../components/devices/deviceState'
  import { useDashboardHost, type HostDevice } from '../../device/hostContext'
  import { useMobileHeader } from './header'

  const host = useDashboardHost()
  const stack = useMobileStack()!
  const { switchDevice } = useMobileHeader()
</script>

{#snippet row(Icon: typeof DevicesIcon, label: MessageKey, device: HostDevice, select: () => void)}
  <button class="mobile-row" onclick={() => stack.back(select)}>
    <Icon class="size-5 shrink-0" />
    <span class="shrink-0">{$t(label)}</span>
    <small class="ml-auto min-w-0 truncate text-muted-foreground">{device.name} · {$t(deviceStateLabel[device.state])}</small>
  </button>
{/snippet}

{#if host.canSwitchDevice && host.activeDevice}
  {@const previous = host.previousDevice}
  {#if previous}
    {@render row(ArrowUUpLeftIcon, 'devices.switchPrevious', previous, () => host.selectDevice(previous.handle))}
  {/if}
  {@render row(DevicesIcon, 'devices.switchDevice', host.activeDevice, switchDevice)}
{/if}
