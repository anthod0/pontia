<script lang="ts">
  import { isAbortError } from '../../api/errors'
  import { onDestroy } from 'svelte'
  import { useRailFlyout } from '../layout/railFlyout'
  import { createBotDirectory } from '../../features/bots/botDirectory.svelte'
  import { toast } from 'svelte-sonner'
  import { page } from '$app/state'
  import { t } from '$lib/i18n'
  import { botWorkStatusLabel } from '$lib/i18n/status'
  import { dashboardPath, dashboardRelativePath, navigate } from '$lib/navigation'
  import * as Sidebar from '$lib/components/ui/sidebar/index.js'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js'
  import * as ContextMenu from '$lib/components/ui/context-menu/index.js'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import BotListHeading from './BotListHeading.svelte'
  import { PersistedState, textSerializer, scopedKey } from '$lib/storage'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Popover from '$lib/components/ui/popover'
  import { botTopicView } from '../../features/bots/topicRoute'
  import BotDirectoryButton from './BotDirectoryButton.svelte'
  import BotTopicTree from './BotTopicTree.svelte'
  import BotAvatar from './BotAvatar.svelte'
  import { useDeviceRuntime } from '../../device/context'
  import BotRouteTopicDialog from './BotRouteTopicDialog.svelte'
  import BotSettingsDialog from './BotSettingsDialog.svelte'
  import BotDeleteDialog from './BotDeleteDialog.svelte'
  import BotActionItems from './BotActionItems.svelte'
  import type { Bot } from '../../api/types'

  let { handle, grouped = false, collapsedBot = $bindable() }: { collapsedBot?: string; handle?: string; grouped?: boolean } = $props()
  const device = useDeviceRuntime()
  const activeBotId = $derived(!page.url.pathname.endsWith('/manage') && (handle === undefined || handle === page.params.handle) ? page.params.botId : undefined)
  const view = $derived(botTopicView(page.url.searchParams))
  const inlineTrees = $state<Record<string, BotTopicTree | undefined>>({})
  const remembered = new PersistedState(scopedKey('pontia.sidebarBot', device.id), null, textSerializer)
  $effect(() => { if (activeBotId) remembered.current = activeBotId })
  let selectedBotId = $derived(activeBotId ?? (grouped ? remembered.current : undefined))
  export function createBot() { creating = true }
  let flyout = $state<{bot: Bot; anchor: HTMLElement; href: string} | null>(null)
  let flyoutOpen = $state(false)
  const railFlyout = useRailFlyout()
  const owner = { close: () => { flyoutOpen = false } }
  $effect(() => {
    if (flyoutOpen && rail) railFlyout.open(owner)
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
    if ((dashboardRelativePath(page.url.pathname) === '/bots' || page.url.pathname.endsWith('/manage')) && (!handle || page.params.handle === handle)) return true
    return !currentBot(id) && (!rail || (flyoutOpen && flyout?.bot.bot_id === id))
  })
  let creating = $state(false)
  let topicBotId = $state<string | undefined>()
  let editing = $state<Bot | null>(null)
  let archiving = $state<Bot | null>(null)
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
      if (!isAbortError(error)) toast.error(error instanceof Error ? error.message : String(error), { duration: 6000 })
    }
  }
</script>

{#snippet botMenuItems(Item: typeof DropdownMenu.Item, Separator: typeof DropdownMenu.Separator, bot: Bot)}
  <BotActionItems
    details={() => void navigate('/bots/'+encodeURIComponent(bot.bot_id)+'/manage',undefined,{scope})}
    last={directory.bots?.length===1}
    archive={() => archiving=bot}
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

<Sidebar.Group class={grouped ? 'py-0' : undefined}>
  {#if !grouped}<BotListHeading {scope} oncreate={createBot} oncreateTopic={(id) => topicBotId = id}/>{/if}

  <Sidebar.GroupContent>
    {#if !directory.bots}
      {#if directory.listError}
        <div class="px-2 py-1 text-xs text-muted-foreground group-data-[collapsible=icon]:px-0" role="alert">
          <span class="group-data-[collapsible=icon]:sr-only">{$t('bots.loadFailed')}</span>
          <button class="text-primary" onclick={directory.retry}>{$t('common.retry')}</button>
        </div>
      {:else}
        <Sidebar.MenuSkeleton showIcon role="status" aria-label={$t('common.loading')} />
      {/if}
    {:else if directory.bots.length === 0}
      {#if rail}
        <Sidebar.Menu>
          <Sidebar.MenuItem>
            <Sidebar.MenuButton tooltipContent={$t('bots.create')} onclick={() => { creating = true }}>
              <PlusIcon /><span>{$t('bots.create')}</span>
            </Sidebar.MenuButton>
          </Sidebar.MenuItem>
        </Sidebar.Menu>
      {:else if grouped}
        <p class="px-2 py-1 text-xs text-muted-foreground">{$t('devices.noBots')} · <button onclick={createBot} class="text-primary">{$t('bots.create')}</button></p>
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
        {@const todos = summary?.main_open_todo_count ?? 0}
        {@const path = `/bots/${encodeURIComponent(bot.bot_id)}`}
        {@const active = currentBot(bot.bot_id)}
        {@const stream = active && view.mode === 'stream'}
        {@const open = selectedBotId === bot.bot_id && (active && !stream || collapsedBot !== bot.bot_id)}
        {@const expanded = open && !!inlineTrees[bot.bot_id]?.canExpand()}
        {@const href = scope ? scope + path : dashboardPath(path)}
        <Sidebar.MenuItem class={dragging === bot.bot_id ? 'opacity-50' : undefined}>
          {#if dropTarget?.id === bot.bot_id}
            <span aria-hidden="true" class={`pointer-events-none absolute inset-x-1 z-10 h-0.5 rounded-full bg-primary ${dropTarget.after ? 'bottom-0' : 'top-0'}`}></span>
          {/if}
          <ContextMenu.Root>
            <ContextMenu.Trigger>
              {#snippet child({ props: contextProps })}
                <Sidebar.MenuButton {...contextProps} isActive={active && (rail || stream)} tooltipContent={rail ? undefined : bot.name}
                  class="group-has-data-[sidebar=menu-action]/menu-item:pr-3.5 touch-target:pr-12! h-auto min-h-12 gap-2.5 px-2 py-1.5 max-md:min-h-15 max-md:gap-3 max-md:px-2.5 max-md:py-2 [&_svg]:size-7 max-md:[&_svg]:size-9 group-data-[collapsible=icon]:min-h-0 group-data-[collapsible=icon]:p-1! group-data-[collapsible=icon]:[&_svg]:size-6">
                  {#snippet child({ props })}
                    <a {...props} {href} aria-current={stream ? 'page' : undefined}
                      aria-expanded={!rail ? expanded : undefined}
                      aria-haspopup={rail ? 'dialog' : undefined}
                      onpointerenter={event => {
                        const anchor = event.currentTarget
                        if (rail) railFlyout.hover(event, () => showFlyout(bot, href, anchor))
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
                        if (rail && active) {
                          showFlyout(bot, href, event.currentTarget)
                          return
                        }
                        if (!rail && stream) {
                          collapsedBot = expanded ? bot.bot_id : undefined
                          return
                        }
                        selectedBotId = bot.bot_id
                        collapsedBot = undefined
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
          {#if !rail}
            <BotTopicTree bind:this={inlineTrees[bot.bot_id]} expanded={open} botId={bot.bot_id} {active} {scope} {href}/>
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

{#if rail && flyout}
  <Popover.Root bind:open={flyoutOpen}>
    <Popover.Content role="dialog" aria-label={flyout.bot.name} customAnchor={flyout.anchor} side="right" align="start" class="w-[248px]" onOpenAutoFocus={e => e.preventDefault()}>
      <header class="flex items-center justify-between gap-2 px-2">
        <strong class="truncate">{flyout.bot.name}</strong>
        <BotDirectoryButton {scope} onselect={() => flyoutOpen = false} />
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

{#if archiving}
  <BotDeleteDialog archive bot={archiving} onclose={() => archiving=null} ondone={() => archiving=null} />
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
