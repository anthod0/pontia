<script lang="ts">
  import type { Snippet } from 'svelte'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import StackIcon from 'phosphor-svelte/lib/StackIcon'
  import { t } from '$lib/i18n'
  import type { HostDevice } from '../../device/hostContext'
  let { singleLine = false, customTitle, title, subtitle, device, allDevices, back, backLabel, modal = false, switchDevice, action }: {
    singleLine?: boolean; customTitle?: Snippet | null; title: string; subtitle?: string; allDevices?: boolean; device?: HostDevice | null; back?: () => void; backLabel?: string; modal?: boolean; switchDevice?: () => void; action?: Snippet | null
  } = $props()
</script>

<header class="flex items-center gap-2 px-4 py-2">
  {#if back}<button data-testid="mobile-back" class="mobile-icon mobile-glass" aria-label={backLabel ?? $t(modal ? 'common.close' : 'mobile.back')} onclick={back}>{#if modal}<XIcon />{:else}<CaretLeftIcon />{/if}</button>{/if}
  {#snippet heading()}
    {#if device}
      <span class="flex items-center gap-1 text-xs text-muted-foreground">
        {#if allDevices}
          <StackIcon class="shrink-0" />
          <span>{$t('devices.all')}</span>
        {:else}
          <span class={['size-2 shrink-0 rounded-full', device.state === 'online' ? 'bg-green-600' : 'bg-muted-foreground']}></span>
          <span class="truncate">{device.name}</span>
        {/if}
        {#if switchDevice}<CaretDownIcon class="shrink-0" />{/if}
      </span>
    {/if}
    <span class={['block truncate font-semibold text-heading', device ? 'text-22' : 'text-lg']}>{title}</span>
    {#if subtitle}<small class="block truncate text-muted-foreground">{subtitle}</small>{/if}
  {/snippet}
  {#if customTitle}{@render customTitle()}{:else if switchDevice}<button class="min-h-11 min-w-0 text-left" onclick={switchDevice}>{@render heading()}</button>
  {:else}<h1 class={['min-w-0', back && 'mobile-glass rounded-chip px-4 py-2', singleLine && 'grid h-11 items-center']}>{@render heading()}</h1>{/if}
  <div class="ml-auto flex shrink-0">{@render action?.()}</div>
</header>
