<script lang="ts">
  import { onDestroy, tick, type Snippet } from 'svelte'
  import ListBulletsIcon from 'phosphor-svelte/lib/ListBulletsIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import * as Popover from '$lib/components/ui/popover'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as ContextMenu from '$lib/components/ui/context-menu'
  import { t } from '$lib/i18n'
  import { statusLabel } from '$lib/i18n/status'
  import { dashboardPath, navigate } from '$lib/navigation'
  import { sessionStateDotClass } from '$lib/sessionState'
  import { sessionChatTitle } from '$lib/session-chat/sessionChat'
  import { sessionClientKey } from '../../clients'
  import ClientIcon from '../chat/ClientIcon.svelte'
  import type { SessionView } from '../../api/types'
  import type { WorkspaceGroup } from './workspaceGroups'
  import { useRailFlyout } from './railFlyout'

  let { groups, currentWorkspace, isSessionActive, openSession, handle, sessionMenuItems, busyId }: {
    groups: WorkspaceGroup[]
    currentWorkspace?: string
    isSessionActive: (id: string) => boolean
    openSession: (id: string) => void
    handle?: string
    sessionMenuItems: Snippet<[typeof DropdownMenu.Item, typeof DropdownMenu.Separator, SessionView]>
    busyId: string | null
  } = $props()

  const rail = useRailFlyout()
  const owner = { close, deferHover }
  let selected = $state<string>()
  let anchor = $state<HTMLElement>()
  let content = $state<HTMLDivElement | null>(null)
  let pinned = false
  let inside = false
  let menuOpen = false
  let closeTimer: ReturnType<typeof setTimeout>
  let switchTimer: ReturnType<typeof setTimeout>
  let origin: { x: number; y: number } | undefined
  let pending: (() => void) | undefined
  const group = $derived(groups.find(g => g.id === selected))
  const scope = $derived(handle && '/' + handle)
  const rowClass = 'relative h-[30px] gap-1.5 text-13 data-active:font-semibold focus-visible:ring-inset'

  function cancelSwitch() {
    clearTimeout(switchTimer)
    pending = undefined
    origin = undefined
  }
  function close() {
    clearTimeout(closeTimer)
    cancelSwitch()
    selected = undefined
    pinned = false
    menuOpen = false
    rail.release(owner)
  }
  onDestroy(close)
  $effect(() => { if (selected !== undefined && !group) close() })

  function enter() {
    inside = true
    clearTimeout(closeTimer)
    cancelSwitch()
  }
  function scheduleClose() {
    clearTimeout(closeTimer)
    if (!inside && !pinned && !menuOpen) closeTimer = setTimeout(close, 300)
  }
  function leave(event: PointerEvent, fromButton = false) {
    if (event.pointerType !== 'mouse') return
    inside = false
    if (fromButton) origin = { x: event.clientX, y: event.clientY }
    scheduleClose()
  }
  function setMenuOpen(open: boolean) {
    menuOpen = open
    if (open) clearTimeout(closeTimer)
    else {
      inside = !!(anchor?.matches(':hover') || content?.matches(':hover'))
      scheduleClose()
    }
  }
  function inTriangle(event: PointerEvent) {
    if (!origin || !content) return false
    const rect = content.getBoundingClientRect()
    const width = rect.left - origin.x
    if (width <= 0) return false
    const fraction = (event.clientX - origin.x) / width
    return fraction >= 0 && fraction <= 1 &&
      event.clientY >= origin.y + fraction * (rect.top - origin.y) &&
      event.clientY <= origin.y + fraction * (rect.bottom - origin.y)
  }
  function switchNow() {
    const show = pending
    cancelSwitch()
    show?.()
  }
  function deferHover(event: PointerEvent, show: () => void) {
    if (menuOpen) return true
    if (!inTriangle(event)) return false
    clearTimeout(switchTimer)
    pending = show
    switchTimer = setTimeout(switchNow, 100)
    return true
  }
  function track(event: PointerEvent) {
    if (!origin || event.pointerType !== 'mouse') return
    if (!inTriangle(event)) { switchNow(); scheduleClose(); return }
    scheduleClose()
    if (pending && (event.clientX !== origin.x || event.clientY !== origin.y)) {
      clearTimeout(switchTimer)
      switchTimer = setTimeout(switchNow, 100)
    }
    origin = { x: event.clientX, y: event.clientY }
  }
  function show(id: string, button: HTMLElement) {
    if (id !== selected) pinned = false
    rail.open(owner)
    enter()
    selected = id
    anchor = button
  }
  function focusRow() {
    const row = content?.querySelector<HTMLElement>('a[data-active]') ?? content?.querySelector<HTMLElement>('a')
    row?.focus()
  }
  function closeToButton() { close(); anchor?.focus() }
  function keydown(event: KeyboardEvent) {
    if (menuOpen) return
    const links = Array.from(content?.querySelectorAll('a') ?? [])
    const index = links.indexOf(event.target as HTMLAnchorElement)
    switch (event.key) {
      case 'ArrowLeft': case 'Escape': closeToButton(); break
      case 'Home': links[0]?.focus(); break
      case 'End': links.at(-1)?.focus(); break
      case 'ArrowDown': links[Math.min(index + 1, links.length - 1)]?.focus(); break
      case 'ArrowUp': links[Math.max(index - 1, 0)]?.focus(); break
      default: return
    }
    event.preventDefault()
  }
  function href(path: string) { return scope ? scope + path : dashboardPath(path) }
</script>

<svelte:window onpointermove={track} />

{#each groups as item (item.id)}
  <Sidebar.MenuItem>
    <Sidebar.MenuButton class={'relative justify-center group-data-[collapsible=icon]:p-1.5! ' + (selected === item.id ? 'bg-sidebar-accent/50' : '')}
      aria-label={item.name} aria-haspopup="dialog" aria-expanded={selected === item.id}
      isActive={item.id === currentWorkspace || item.sessions.some(s => isSessionActive(s.session_id))}
      onpointerenter={event => {
        const button = event.currentTarget
        if (item.id === selected) enter()
        else rail.hover(event, () => show(item.id, button))
      }}
      onpointerleave={event => { if (item.id === selected) leave(event, true); else if (pending) { clearTimeout(switchTimer); pending = undefined } }}
      onclick={event => {
        if (item.id === selected && pinned) { close(); return }
        show(item.id, event.currentTarget)
        pinned = true
      }}
      onkeydown={async event => {
        if (event.key === 'Escape' && selected === item.id) { closeToButton(); return }
        if (!['Enter', ' ', 'ArrowRight'].includes(event.key)) return
        event.preventDefault()
        show(item.id, event.currentTarget)
        pinned = true
        await tick()
        focusRow()
      }}>
      <span aria-hidden="true" style:background-color={item.color}
        class={'flex size-5 shrink-0 items-center justify-center rounded-tooltip bg-muted font-semibold leading-none ' + (item.color ? 'text-white ' : 'text-muted-foreground ') + (Array.from(item.mark).length > 1 ? 'text-[9px] tracking-[-0.03em]' : 'text-[11px] tracking-[-0.01em]')}>{item.mark}</span>
      {#if item.state}<span role="img" aria-label={statusLabel(item.state, $t)} class={'pointer-events-none absolute right-1 bottom-1 size-1.5 rounded-full ring-1 ring-sidebar ' + sessionStateDotClass(item.state)}></span>{/if}
    </Sidebar.MenuButton>
  </Sidebar.MenuItem>
{/each}

{#if group && anchor}
  <Popover.Root open onOpenChange={open => { if (!open) close() }}>
    <Popover.Content bind:ref={content} customAnchor={anchor} side="right" align="start" role="dialog" aria-label={group.name}
      class="w-[248px] before:absolute before:inset-y-0 before:-left-[5px] before:w-[5px]"
      onpointerenter={enter} onpointerleave={event => leave(event)} onkeydown={keydown}
      onOpenAutoFocus={event => event.preventDefault()} onCloseAutoFocus={event => event.preventDefault()}
      onEscapeKeydown={event => { event.preventDefault(); closeToButton() }}
      onInteractOutside={event => { if (menuOpen || anchor?.contains(event.target as Node)) event.preventDefault() }}>
      <strong class="truncate px-2" title={group.path}>{group.name}</strong>
      <Sidebar.MenuSub class="mx-0 min-h-0 overflow-y-auto border-0 px-0">
        {#each group.sessions as session (session.session_id)}
          {@const title = sessionChatTitle(session, $t)}
          <Sidebar.MenuSubItem class="group/row relative">
            <ContextMenu.Root onOpenChange={setMenuOpen}>
              <ContextMenu.Trigger>
                {#snippet child({ props })}
                  <Sidebar.MenuSubButton {...props} href={href('/chat/' + session.session_id)} isActive={isSessionActive(session.session_id)} class={rowClass + ' pr-7'}
                    onclick={event => { event.preventDefault(); close(); openSession(session.session_id) }}>
                    <ClientIcon clientType={session.client_type} clientKey={sessionClientKey(session)} />
                    <span class="truncate">{title}</span>
                    {#if session.pinned_at}<PushPinIcon class="size-3! text-muted-foreground" aria-label={$t('sessions.pinnedSession')}/>{/if}
                  </Sidebar.MenuSubButton>
                {/snippet}
              </ContextMenu.Trigger>
              <ContextMenu.Content class="w-44" aria-label={title}>{@render sessionMenuItems(ContextMenu.Item, ContextMenu.Separator, session)}</ContextMenu.Content>
            </ContextMenu.Root>
            <span class="pointer-events-none absolute top-[5px] right-1 flex size-5 items-center justify-center group-focus-within/row:opacity-0 group-hover/row:opacity-0" aria-label={statusLabel(session.state, $t)}>
              <span class={'size-2 rounded-full ' + sessionStateDotClass(session.state)}></span>
            </span>
            <DropdownMenu.Root onOpenChange={setMenuOpen}>
              <DropdownMenu.Trigger aria-label={$t('sessions.actionsFor', {name: title})} disabled={busyId === session.session_id}
                class="absolute top-[5px] right-1 flex size-5 items-center justify-center rounded-item opacity-0 hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-sidebar-ring group-focus-within/row:opacity-100 group-hover/row:opacity-100 data-open:opacity-100">
                <DotsThreeVerticalIcon class="size-4" />
              </DropdownMenu.Trigger>
              <DropdownMenu.Content aria-label={title} side="right" align="start" class="w-44">{@render sessionMenuItems(DropdownMenu.Item, DropdownMenu.Separator, session)}</DropdownMenu.Content>
            </DropdownMenu.Root>
          </Sidebar.MenuSubItem>
        {/each}
        <Sidebar.MenuSubItem>
          <Sidebar.MenuSubButton href={href('/sessions?workspace=' + encodeURIComponent(group.id))} class={rowClass + ' data-[size=md]:text-13 font-normal text-muted-foreground hover:text-heading'}
            onclick={event => { event.preventDefault(); const workspace = group!.id; close(); void navigate('/sessions', { workspace }, { scope }) }}>
            <span class="flex w-4 shrink-0 justify-center"><ListBulletsIcon class="size-[13px]"/></span><span>{$t('sessions.all')}</span>
          </Sidebar.MenuSubButton>
        </Sidebar.MenuSubItem>
      </Sidebar.MenuSub>
    </Popover.Content>
  </Popover.Root>
{/if}
