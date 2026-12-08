<script lang="ts">
  import { onDestroy } from 'svelte'
  import { useRailFlyout } from '../layout/railFlyout'
  import { createBotDirectory } from '../../features/bots/botDirectory.svelte'
  import { toast } from 'svelte-sonner'
  import { page } from '$app/state'
  import { t } from '$lib/i18n'
  import { botWorkStatusLabel } from '$lib/i18n/status'
  import { dashboardPath, navigate } from '$lib/navigation'
  import * as Sidebar from '$lib/components/ui/sidebar/index.js'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js'
  import * as ContextMenu from '$lib/components/ui/context-menu/index.js'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import HashIcon from 'phosphor-svelte/lib/HashIcon'
  import { useTopicColumn } from '../../features/bots/topicColumn.svelte'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Popover from '$lib/components/ui/popover'
  import { botTopicView } from '../../features/bots/topicRoute'
  import BotAllTopicsButton from './BotAllTopicsButton.svelte'
  import BotTopicTree from './BotTopicTree.svelte'
  import BotAvatar from './BotAvatar.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import BotRouteTopicDialog from './BotRouteTopicDialog.svelte'
  import BotSettingsDialog from './BotSettingsDialog.svelte'
  import BotDeleteDialog from './BotDeleteDialog.svelte'
  import BotActionItems from './BotActionItems.svelte'
  import type { Bot } from '../../api/types'

  let { handle }: { handle?: string } = $props()
  const column = useTopicColumn()
  const device = useDeviceRuntime()
  const activeBotId = $derived(handle === undefined || handle === page.params.handle ? page.params.botId : undefined)
  const view = $derived(botTopicView(page.url.searchParams))
  const inlineTrees = $state<Record<string, BotTopicTree | undefined>>({})
  let selection = $derived({ botId: activeBotId, collapsed: false })
  let flyout = $state<{bot: Bot; anchor: HTMLElement; href: string} | null>(null)
  let flyoutOpen = $state(false)
  const railFlyout = useRailFlyout()
  const owner = { close: () => { flyoutOpen = false } }
  $effect(() => {
    if (flyoutOpen && rail && !column.visible) railFlyout.open(owner)
    else railFlyout.release(owner)
  })
  onDestroy(() => railFlyout.release(owner))
  function showFlyout(bot: Bot, href: string, anchor: HTMLElement) {
    railFlyout.open(owner)
    flyout = {bot, href, anchor}
    flyoutOpen = true
  }
  const sidebar = Sidebar.useSidebar()
  const scope = $derived(handle ? `/${handle}` : undefined)
  function currentBot(id: string) {
    return activeBotId === id
  }
  const directory = createBotDirectory(device, id => {
    return !currentBot(id) && (!rail || column.visible || (flyoutOpen && flyout?.bot.bot_id === id))
  })
  let creating = $state(false)
  let topicBotId = $state<string | undefined>()
  let editing = $state<Bot | null>(null)
  let deleting = $state<Bot | null>(null)
  let menu = $state<{ bot: Bot; row: HTMLElement } | null>(null)
  let menuOpen = $state(false)

  let dragging = $state<string | null>(null)
  let dropTarget = $state<{ id: string; after: boolean } | null>(null)

  function clearDrag() {
    dragging = null
    dropTarget = null
  }

  function belowMiddle(event: DragEvent) {
    const row = (event.currentTarget as HTMLElement).getBoundingClientRect()
    return event.clientY >= row.top + row.height / 2
  }

  const rail = $derived(sidebar.state === 'collapsed')

  // Like the /reload command in the Bot chat: the next message starts a new Bot Session generation.
  async function reload(bot: Bot) {
    try {
      await directory.reload(bot.bot_id)
      toast.success($t('bots.reloadReady'))
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error), { duration: 6000 })
    }
  }
</script>

{#snippet botMenuItems(Item: typeof DropdownMenu.Item, Separator: typeof DropdownMenu.Separator, bot: Bot)}
  <BotActionItems
    edit={() => { editing = bot }}
    reload={() => void reload(bot)}
    remove={() => { deleting = bot }}
    reloading={directory.reloading === bot.bot_id}
  >
    {#snippet item(action, children)}
      <Item disabled={action.disabled} variant={action.destructive ? 'destructive' : 'default'} onSelect={action.select}>
        {@render children()}
      </Item>
    {/snippet}
    {#snippet separator()}<Separator />{/snippet}
  </BotActionItems>
{/snippet}

<Sidebar.Group>
  <Sidebar.GroupLabel class="sticky top-0 z-10 flex h-7 items-center gap-1 bg-sidebar p-0 pr-0.5 pl-2 max-md:h-9 group-data-[collapsible=icon]:hidden">
    <span class="text-13 font-semibold text-heading max-md:text-sm">{$t('bots.title')}</span>
    <span class="flex-1"></span>
    {#if !rail && !column.visible}
      <BotAllTopicsButton botId={activeBotId} {scope} />
    {/if}
    {#if !column.visible && column.botPage()}
      {@const fits = column.fits()}
      <button
        type="button"
        class="inline-flex size-6 items-center justify-center rounded-item text-muted-foreground hover:bg-sidebar-accent aria-disabled:opacity-50"
        aria-label={$t('botTopics.detach')}
        aria-disabled={!fits}
        onclick={() => { if (fits) column.setDetached(true) }}
      >
        <HashIcon class="size-4" />
      </button>
    {/if}
    <DropdownMenu.Root>
      <DropdownMenu.Trigger
        class="inline-flex size-6 shrink-0 items-center justify-center rounded-full p-0 text-muted-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground focus-visible:ring-2 focus-visible:ring-sidebar-ring focus-visible:outline-hidden max-md:size-9 [&>svg]:size-[15px] max-md:[&>svg]:size-[18px]"
        aria-label={$t('bots.createMenu')}
        title={$t('bots.createMenu')}
      >
        <PlusIcon />
      </DropdownMenu.Trigger>
      <DropdownMenu.Content align="end">
        <DropdownMenu.Item onSelect={() => creating = true}>{$t('bots.create')}</DropdownMenu.Item>
        <DropdownMenu.Item disabled={!page.params.botId} onSelect={() => topicBotId = page.params.botId}>
          {$t('bots.createTopic')}
        </DropdownMenu.Item>
      </DropdownMenu.Content>
    </DropdownMenu.Root>
  </Sidebar.GroupLabel>
  <Sidebar.GroupContent>
    {#if directory.bots?.length === 0}
      {#if rail}
        <Sidebar.Menu>
          <Sidebar.MenuItem>
            <Sidebar.MenuButton tooltipContent={$t('bots.create')} onclick={() => { creating = true }}>
              <PlusIcon /><span>{$t('bots.create')}</span>
            </Sidebar.MenuButton>
          </Sidebar.MenuItem>
        </Sidebar.Menu>
      {:else}
        <div class="mt-1 flex flex-col gap-2.5 rounded-item border border-dashed p-3.5">
          <p class="text-sm font-semibold text-heading">{$t('bots.setupFirst')}</p>
          <p class="text-13 leading-normal text-muted-foreground">{$t('bots.sidebarSetupDescription')}</p>
          <Button class="max-md:h-11" onclick={() => { creating = true }}><PlusIcon />{$t('bots.create')}</Button>
        </div>
      {/if}
    {/if}
    <Sidebar.Menu>
      {#each directory.bots ?? [] as bot, index (bot.bot_id)}
        {@const summary = directory.summaries[index]}
        {@const status = summary?.status}
        {@const working = !!status && status.kind !== 'idle'}
        {@const todos = summary?.open_todo_count ?? 0}
        {@const path = `/bots/${encodeURIComponent(bot.bot_id)}`}
        {@const active = currentBot(bot.bot_id)}
        {@const stream = active && view.mode === 'stream'}
        {@const selected = selection.botId === bot.bot_id && (!stream || !selection.collapsed)}
        {@const expanded = selected && !!inlineTrees[bot.bot_id]?.canExpand()}
        {@const href = scope ? scope + path : dashboardPath(path)}
        <Sidebar.MenuItem class={dragging === bot.bot_id ? 'opacity-50' : undefined}>
          {#if dropTarget?.id === bot.bot_id}
            <span aria-hidden="true" class={`pointer-events-none absolute inset-x-1 z-10 h-0.5 rounded-full bg-primary ${dropTarget.after ? 'bottom-0' : 'top-0'}`}></span>
          {/if}
          <ContextMenu.Root>
            <ContextMenu.Trigger>
              {#snippet child({ props: contextProps })}
                <Sidebar.MenuButton {...contextProps} isActive={active && (rail || column.visible || view.mode !== 'detail')} tooltipContent={rail ? undefined : bot.name}
                  class="group-has-data-[sidebar=menu-action]/menu-item:pr-3.5 touch-target:pr-12! h-auto min-h-12 gap-2.5 px-2 py-1.5 max-md:min-h-15 max-md:gap-3 max-md:px-2.5 max-md:py-2 [&_svg]:size-7 max-md:[&_svg]:size-9 group-data-[collapsible=icon]:min-h-0 group-data-[collapsible=icon]:p-1! group-data-[collapsible=icon]:[&_svg]:size-6">
                  {#snippet child({ props })}
                    <a {...props} {href} aria-current={stream ? 'page' : undefined}
                      aria-expanded={!rail && !column.visible ? expanded : undefined}
                      aria-haspopup={rail && !column.visible ? 'dialog' : undefined}
                      onpointerenter={event => {
                        const anchor = event.currentTarget
                        if (rail && !column.visible) railFlyout.hover(event, () => showFlyout(bot, href, anchor))
                      }}
                      draggable={(directory.bots?.length ?? 0) > 1}
                      ondragstart={(event) => {
                        if (!event.dataTransfer) return
                        event.dataTransfer.effectAllowed = 'move'
                        event.dataTransfer.setData('application/x-pontia-bot', bot.bot_id)
                        dragging = bot.bot_id
                      }}
                      ondragover={(event) => {
                        if (!dragging || dragging === bot.bot_id) return
                        event.preventDefault()
                        if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
                        dropTarget = { id: bot.bot_id, after: belowMiddle(event) }
                      }}
                      ondragleave={(event) => {
                        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) dropTarget = null
                      }}
                      ondrop={(event) => {
                        if (!dragging) return
                        event.preventDefault()
                        directory.move(dragging, bot.bot_id, belowMiddle(event))
                        clearDrag()
                      }}
                      ondragend={clearDrag}
                      onclick={(event) => {
                        event.preventDefault()
                        if (rail && !column.visible && active) {
                          showFlyout(bot, href, event.currentTarget)
                          return
                        }
                        if (!rail && !column.visible && stream) {
                          selection = { botId: bot.bot_id, collapsed: expanded }
                          return
                        }
                        selection = { botId: bot.bot_id, collapsed: false }
                        flyoutOpen = false
                        void navigate(path, undefined, { scope, preserveSidePanel: true })
                      }}>
                      <span class="relative shrink-0">
                        <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} {working} />
                        {#if todos > 0}
                          <span role="img" aria-label={$t('bots.openTodos', { count: todos })}
                            class="pointer-events-none absolute -top-[3px] -right-[3px] group-data-[collapsible=icon]:top-0 group-data-[collapsible=icon]:right-0 size-2 rounded-full bg-primary ring-2 ring-sidebar transition-[box-shadow] duration-[80ms] group-hover/menu-button:ring-sidebar-accent group-data-active/menu-button:ring-sidebar-accent max-md:size-2.5"></span>
                        {/if}
                      </span>
                      <span class="flex min-w-0 flex-1 flex-col gap-px group-data-[collapsible=icon]:sr-only">
                        <span class="truncate font-medium text-heading group-data-[active=true]/menu-button:font-semibold max-md:text-base">{bot.name}</span>
                        {#if working}
                          <span class="truncate text-xs text-primary max-md:text-13">{botWorkStatusLabel(status, $t)}</span>
                        {/if}
                      </span>
                    </a>
                  {/snippet}
                </Sidebar.MenuButton>
              {/snippet}
            </ContextMenu.Trigger>
            <ContextMenu.Content aria-label={$t('bots.actions')} class="w-auto min-w-44">
              {@render botMenuItems(ContextMenu.Item, ContextMenu.Separator, bot)}
            </ContextMenu.Content>
          </ContextMenu.Root>
          {#if !rail && !column.visible}
            <BotTopicTree bind:this={inlineTrees[bot.bot_id]} expanded={selected} botId={bot.bot_id} {active} {scope} {href}/>
          {/if}
          <Sidebar.MenuAction class="hidden touch-target:flex touch-target:size-11 touch-target:right-0 touch-target:after:hidden"
            aria-label={`${bot.name} · ${$t('bots.actions')}`} aria-haspopup="menu" aria-expanded={menuOpen && menu?.bot.bot_id === bot.bot_id}
            onclick={event => {
              const row = event.currentTarget as HTMLElement
              menu = { bot, row }
              menuOpen = true
            }}>
            <DotsThreeVerticalIcon />
          </Sidebar.MenuAction>
        </Sidebar.MenuItem>
      {/each}
    </Sidebar.Menu>
  </Sidebar.GroupContent>
</Sidebar.Group>

{#if rail && !column.visible && flyout}
  <Popover.Root bind:open={flyoutOpen}>
    <Popover.Content role="dialog" aria-label={flyout.bot.name} customAnchor={flyout.anchor} side="right" align="start" class="w-[248px]" onOpenAutoFocus={e => e.preventDefault()}>
      <header class="flex items-center justify-between gap-2 px-2">
        <strong class="truncate">{flyout.bot.name}</strong>
        <BotAllTopicsButton botId={flyout.bot.bot_id} {scope} onselect={() => flyoutOpen = false} />
      </header>
      {#key flyout.bot.bot_id}<BotTopicTree botId={flyout.bot.bot_id} active={currentBot(flyout.bot.bot_id)} href={flyout.href} {scope} flyout onselect={() => flyoutOpen = false}/>{/key}
    </Popover.Content>
  </Popover.Root>
{/if}

<DropdownMenu.Root bind:open={menuOpen}>
  <DropdownMenu.Content aria-label={$t('bots.actions')} side="bottom" align="start" sideOffset={2} class="w-auto min-w-44"
    onCloseAutoFocus={(event) => { event.preventDefault(); if (!editing && !deleting && menu?.row.isConnected) menu.row.focus() }}>
    {#if menu}
      {@const bot = menu.bot}
      {@render botMenuItems(DropdownMenu.Item, DropdownMenu.Separator, bot)}
    {/if}
  </DropdownMenu.Content>
</DropdownMenu.Root>

{#if editing}
  <BotSettingsDialog bot={editing} onclose={() => { editing = null }} onsaved={() => { editing = null }} />
{/if}

{#if deleting}
  <BotDeleteDialog bot={deleting} onclose={() => { deleting = null }} ondone={() => { deleting = null }} />
{/if}

{#if creating}
  <BotSettingsDialog onclose={() => { creating = false }} onsaved={(bot) => {
    creating = false
    void navigate(`/bots/${encodeURIComponent(bot.bot_id)}`, undefined, { scope })
  }} />
{/if}

<BotRouteTopicDialog bind:topicBotId {scope} />
