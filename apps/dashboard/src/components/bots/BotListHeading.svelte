<script lang="ts">
  import { page } from '$app/state'
  import { t } from '$lib/i18n'
  import * as Sidebar from '$lib/components/ui/sidebar/index.js'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import BotAllTopicsButton from './BotAllTopicsButton.svelte'
  let { activeBotId, scope, grouped = false, oncreate, oncreateTopic, disabled = false }: {
    activeBotId?: string; scope?: string; grouped?: boolean; oncreate: () => void; oncreateTopic: (id: string) => void; disabled?: boolean
  } = $props()
  const sidebar = Sidebar.useSidebar()
  const rail = $derived(sidebar.state === 'collapsed')
</script>
  <Sidebar.GroupLabel class={[(grouped ? 'h-8 mx-2' : 'h-7'), 'sticky top-0 z-10 flex items-center gap-1 bg-sidebar p-0 pr-0.5 pl-2 max-md:h-9 group-data-[collapsible=icon]:hidden']}>
    <span class="text-13 font-semibold text-heading max-md:text-sm">{$t('bots.title')}</span>
    <span class="flex-1"></span>
    {#if !rail}
      <BotAllTopicsButton botId={activeBotId} {scope} />
    {/if}
    <DropdownMenu.Root>
      <DropdownMenu.Trigger {disabled}
        class="inline-flex size-6 shrink-0 items-center justify-center rounded-full p-0 text-muted-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-hidden max-md:size-9 [&>svg]:size-[15px] max-md:[&>svg]:size-[18px]"
        aria-label={$t('bots.createMenu')}
        title={$t('bots.createMenu')}
      >
        <PlusIcon />
      </DropdownMenu.Trigger>
      <DropdownMenu.Content align="end">
        <DropdownMenu.Item onSelect={oncreate}>{$t('bots.create')}</DropdownMenu.Item>
        <DropdownMenu.Item disabled={!page.params.botId} onSelect={() => oncreateTopic(page.params.botId!)}>
          {$t('bots.createTopic')}
        </DropdownMenu.Item>
      </DropdownMenu.Content>
    </DropdownMenu.Root>
  </Sidebar.GroupLabel>
