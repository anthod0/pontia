<script lang="ts">
  import BotTopicNavSkeleton from './BotTopicNavSkeleton.svelte'
  import { page } from '$app/state'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import BotRouteTopicDialog from './BotRouteTopicDialog.svelte'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import { useTopicColumn } from '../../features/bots/topicColumn.svelte'
  import BotAllTopicsButton, { topicHeaderButton } from './BotAllTopicsButton.svelte'
  import { focusAdjacentTopic } from '../../features/bots/topicNavigation'

  import DeviceTopicRows from './DeviceTopicRows.svelte'
  import DeviceProvider from '../../device/DeviceProvider.svelte'
  import type { HostDevice } from '../../device/hostContext'
  import DeviceSectionLabel from '../../shell/desktop/DeviceSectionLabel.svelte'
  let { handle, devices }: { handle?: string; devices?: HostDevice[] } = $props()
  let topicBotId = $state<string>()
  const column = useTopicColumn()
  function keyboardNavigation(element: HTMLElement) {
    element.addEventListener('keydown', focusAdjacentTopic)
    return {destroy: () => element.removeEventListener('keydown', focusAdjacentTopic)}
  }
  const active = $derived(devices?.find(device => device.handle === handle))
  const scope = $derived(handle ? '/' + handle : undefined)
</script>

<nav aria-label={$t('botTopics.column')} class="sticky top-0 flex h-svh w-(--topic-column-width) shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground">
  <header class="flex h-14 shrink-0 items-center gap-2 border-b border-sidebar-border px-3">
    <h2 class="flex-1 text-sm font-semibold">{$t('botTopics.topics')}</h2>
    <BotAllTopicsButton botId={page.params.botId} {scope} />
    <Button {...topicHeaderButton} aria-label={$t('bots.createTopic')} title={$t('bots.createTopic')}
      disabled={!page.params.botId || (!!devices && active?.state !== 'online')} onclick={() => topicBotId = page.params.botId}>
      <PlusIcon />
    </Button>
    <Button {...topicHeaderButton} aria-label={$t('botTopics.reattach')} title={$t('botTopics.reattach')} onclick={() => column.setDetached(false)}>
      <CaretLeftIcon />
    </Button>
  </header>
  <div use:keyboardNavigation class="min-h-0 overflow-y-auto">
    {#if devices}
      {#each devices as target (target.handle)}
        <section aria-label={target.name}>
          <DeviceSectionLabel device={target} current={target.handle === handle} column />
          {#if target.state === 'online' && target.runtime}
            {#key target.runtime}<DeviceProvider device={target.runtime}><DeviceTopicRows handle={target.handle}/></DeviceProvider>{/key}
          {:else if target.state === 'connecting'}<div class="px-2 py-1"><BotTopicNavSkeleton showIcon /></div>{/if}
        </section>
      {/each}
    {:else}<DeviceTopicRows {handle}/>{/if}
  </div>
</nav>

{#if devices}
  {#if active?.runtime}
    {#key active.runtime}<DeviceProvider device={active.runtime}><BotRouteTopicDialog bind:topicBotId {scope}/></DeviceProvider>{/key}
  {/if}
{:else}<BotRouteTopicDialog bind:topicBotId {scope}/>{/if}
