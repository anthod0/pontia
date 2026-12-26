<script lang="ts">
  import { githubStar } from '$lib/githubStar.svelte'
  import StarPrompt from '../../components/layout/StarPrompt.svelte'
  import { navigate } from '$lib/navigation'
  import ArrowUpRightIcon from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import { t } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import BotSettingsForm from '../../components/bots/BotSettingsForm.svelte'
  import { useMobileDirectory } from '../../features/bots/mobileDirectory'
  import { useDeviceRuntime } from '../../device/context'
  import { useDashboardHost } from '../../device/hostContext'
  import CachedBotRows from '../../components/bots/CachedBotRows.svelte'
  import DeviceProvider from '../../device/DeviceProvider.svelte'
  import { deviceStateLabel, deviceStateDotClass } from '../../components/devices/deviceState'
  import MobileBotRows from './MobileBotRows.svelte'

  const host = useDashboardHost()
  const directory = useMobileDirectory()!
  const device = useDeviceRuntime()
  let { active, allDevices }: { active: boolean; allDevices: boolean } = $props()
  export { createAction }
  const stack = useMobileStack()!
</script>

{#snippet form()}<BotSettingsForm
    oncancel={() => stack.back()}
    onsaved={() => {
      void device.queryClient.invalidateQueries({ queryKey: ['bots'] })
      stack.back()
    }}
  />{/snippet}
{#snippet createAction()}
  <button class="mobile-icon mobile-glass" aria-label={$t('bots.title')} onclick={() => void navigate('/bots')}><ArrowUpRightIcon /></button>
  {#if (!allDevices || host.activeDevice?.state === 'online') && (allDevices || directory.error || directory.bots?.length !== 0)}
    <button
      class="mobile-icon mobile-glass"
      aria-label={$t('bots.create')}
      onclick={() => stack.open({ title: $t('bots.create'), content: form, modal: true })}><PlusIcon /></button
    >
  {/if}
{/snippet}

{#if allDevices}
  {#each host.devices as item, index (item.handle)}
    {@const current = item.handle === host.activeDevice?.handle}
    <section aria-label={item.name} class:mt-3={index > 0 && (item.state === 'online' || host.devices[index - 1].state === 'online')}>
      <div class="flex h-8 items-center gap-2 text-xs text-muted-foreground">
        <span class={['size-1.5 shrink-0 rounded-full', deviceStateDotClass[item.state], item.state === 'connecting' && 'ring-2 ring-busy/20']}></span>
        <h2 class={['flex-1 truncate', current ? 'font-semibold text-heading' : 'font-medium']}>{item.name}</h2>
        {#if item.state !== 'online'}
          <span>{$t(deviceStateLabel[item.state])}</span>
          {#if item.state !== 'connecting'}
            <button class="min-h-11 text-primary" onclick={() => host.retryDevice(item.handle)}>{$t('devices.retryConnection')}</button>
          {/if}
        {/if}
      </div>
      {#if item.runtime}
        {#key item.runtime}
          <DeviceProvider device={item.runtime}>
            {#if item.state === 'online'}
              <MobileBotRows {active} scope={'/' + item.handle} remote={!current} />
            {:else}
              <CachedBotRows scope={'/' + item.handle} mobile connecting={item.state === 'connecting'} />
            {/if}
          </DeviceProvider>
        {/key}
      {/if}
    </section>
  {/each}
{:else}
  <MobileBotRows {active} />
{/if}

{#if active && (githubStar.pending || githubStar.thanks) && !stack.layers.length && directory.bots}<StarPrompt />{/if}
