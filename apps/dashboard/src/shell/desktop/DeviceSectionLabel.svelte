<script lang="ts">
  import type { Snippet } from 'svelte'
  import { t } from '$lib/i18n'
  import type { HostDevice } from '../../device/hostContext'
  import { deviceStateDotClass, deviceStateLabel } from '../../components/devices/deviceState'
  let { device, actions, current, column = false }: {device: HostDevice; current: boolean; actions?: Snippet; column?: boolean} = $props()
  const title = $derived(device.name + ' · ' + $t(deviceStateLabel[device.state]))
  const words = $derived(device.name.trim().split(/\s+/))
  const abbreviation = $derived((words.length > 1
    ? words[0][0] + words[1][0]
    : device.name.slice(0, 2)).toUpperCase())
</script>
<div class={['group/label sticky z-10 flex h-[26px] items-center gap-1.5 bg-sidebar px-2.5 group-data-[collapsible=icon]:hidden', column ? 'top-0' : 'top-8', actions && 'hover:bg-sidebar-accent focus-within:bg-sidebar-accent']} {title}>
  <span class={['size-1.5 shrink-0 rounded-full', deviceStateDotClass[device.state], device.state === 'connecting' && 'ring-3 ring-busy/25']} aria-label={$t(deviceStateLabel[device.state])}></span>
  <h3 class={['max-w-[150px] truncate text-xs', current ? 'font-semibold text-heading' : 'font-medium text-muted-foreground']}>{device.name}</h3>
  <span class={['h-px min-w-3 flex-1 bg-sidebar-border/70', actions && 'group-hover/label:invisible group-focus-within/label:invisible']}></span>
  {#if device.state !== 'online'}<span class={['text-[11.5px] text-muted-foreground', actions && 'group-hover/label:hidden group-focus-within/label:hidden']}>{$t(deviceStateLabel[device.state])}</span>{/if}
  {#if actions}<div class="flex items-center gap-1 opacity-0 absolute right-2 pointer-events-none group-hover/label:static group-hover/label:pointer-events-auto group-hover/label:opacity-100 group-focus-within/label:static group-focus-within/label:pointer-events-auto group-focus-within/label:opacity-100">{@render actions()}</div>{/if}
</div>
{#if !column}
  <h3 {title} class={['mx-auto mt-1 hidden w-[18px] border-t border-sidebar-border py-1 text-center text-[9.5px] font-semibold group-data-[collapsible=icon]:block', current ? 'text-heading' : 'text-muted-foreground', device.state === 'offline' && 'opacity-60']}>{abbreviation}</h3>
{/if}
