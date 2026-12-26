<script lang="ts">
  import { useTopBarTopic } from './topBarAction'
  import { t } from "$lib/i18n"
  import { createAllBots } from '../../features/bots/botDirectory.svelte'
  import { navigate } from '$lib/navigation'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import { useDeviceRuntime } from '../../device/context';
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import BotAvatar from '../bots/BotAvatar.svelte'
  import { dashboardRelativePath } from '$lib/dashboardRoutes'
  import { sessionChatTitle } from '$lib/session-chat/sessionChat'
  import RenameSessionDialog from '../chat/RenameSessionDialog.svelte'
  import BotSettingsDialog from '../bots/BotSettingsDialog.svelte'
  import { isSettingsPath, isSettingsSectionActive, settingsSections } from '../settings/sections'
  import { snapshotSessionOverview } from "../../queries/sessionOverview";
  import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon'
  let {deviceName}: {deviceName?: string} = $props()
  const topicCapsule = useTopBarTopic()
  const device = useDeviceRuntime();
  const { sessionDetail, sessionDetailError, updateSessionTitle } = device.sessions;
  const { createSessionOverviewQuery } = device.sessionOverview;

  let currentPath = $state(dashboardRelativePath())
  const overviewQuery = createSessionOverviewQuery()
  const overview = $derived(snapshotSessionOverview(overviewQuery.data))
  let renameDialogOpen = $state(false)
  let botSettingsOpen = $state(false)
  let renameBusy = $state(false)
  let renameError = $state<string | null>(null)

  function updatePath(): void {
    currentPath = dashboardRelativePath()
  }

  function updatePathAfterNavigation(): void {
    setTimeout(updatePath, 0)
  }

  function isChatPath(path: string): boolean {
    return path === '/chat' || path === '/new' || path === '/' || path === '/bot' || path.startsWith('/chat/') || /^\/bots\/[^/]+$/.test(path)
  }

  const sessionId = $derived(currentPath.startsWith('/chat/') ? decodeURIComponent(currentPath.split('/')[2] ?? '') : '')
  const botId = $derived(currentPath.startsWith('/bots/') && !currentPath.endsWith('/manage') ? decodeURIComponent(currentPath.split('/')[2] ?? '') : '')
  const bots = createAllBots(device,()=>!!botId)
  const currentBot = $derived(bots.data?.find(bot => bot.bot_id === botId))
  const overviewSession = $derived(
    overview.pinned.find((item) => item.session_id === sessionId)
      ?? overview.active.find((item) => item.session_id === sessionId)
      ?? overview.list.find((item) => item.session_id === sessionId)
      ?? null
  )
  const session = $derived(sessionId
    ? ($sessionDetail?.session.session_id === sessionId ? $sessionDetail.session : ($sessionDetailError ? null : overviewSession))
    : null)
  const title = $derived(session ? sessionChatTitle(session, $t) : '')
  const chatPath = $derived(isChatPath(currentPath))
  const settingsPath = $derived(isSettingsPath(currentPath))
  const settingsTitle = $derived($t(settingsSections.find((section) => isSettingsSectionActive(section, currentPath))?.label ?? 'settings.title'))
  function openRenameDialog(): void {
    renameError = null
    renameDialogOpen = true
  }

  async function confirmRename(nextTitle: string | null): Promise<void> {
    if (!session) return
    renameBusy = true
    renameError = null
    try {
      await updateSessionTitle(session.session_id, nextTitle)
      renameDialogOpen = false
    } catch (error) {
      renameError = error instanceof Error ? error.message : String(error)
    } finally {
      renameBusy = false
    }
  }
</script>

<svelte:window onpopstate={updatePath} onclick={updatePathAfterNavigation} />

<header class={['flex items-center', chatPath ? 'pointer-events-none h-12 gap-2 px-4' : settingsPath ? 'bg-surface h-12' : 'bg-surface h-8 px-4']}>
  {#if settingsPath}
    <h1 class="px-6 text-base font-semibold text-heading">{settingsTitle}</h1>
  {:else if title || currentBot || (chatPath && deviceName)}
    <div class={['flex min-w-0 items-center gap-1', $topicCapsule && 'shrink-0', chatPath && 'pointer-events-auto h-8 rounded-chip bg-popover px-1 border border-border']}>
      {#if deviceName}
        <span class="ml-2 flex min-w-0 items-center gap-1.5 text-13 text-muted-foreground @max-[30rem]:hidden"><DesktopIcon size={14}/><span class="max-w-36 truncate">{deviceName}</span>{#if title || currentBot}<span aria-hidden="true">/</span>{/if}</span>
      {/if}
      {#if botId && currentBot}
        <h1 class="mx-1 min-w-0 max-w-80">
          <Menu.Root><Menu.Trigger
            class="flex w-full min-w-0 items-center gap-1.5 rounded-chip px-2 text-left text-sm font-normal text-heading focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none py-0.5"
            title={currentBot.name}
            aria-label={currentBot.name}
          >
            <BotAvatar shape={currentBot.avatar_shape} color={currentBot.avatar_color} class="size-5" />
            <span class={['min-w-0 truncate', $topicCapsule && '@max-[30rem]:hidden']}>{currentBot.name}</span>
            {#if currentBot.archived_at}<span class="rounded-chip bg-muted px-2 text-xs">{$t('botTopics.archived')}</span>{/if}
          </Menu.Trigger>
          <Menu.Content align="start">
            <Menu.Item onSelect={()=>void navigate('/bots/'+encodeURIComponent(botId)+'/manage')}>{$t('bots.details')}</Menu.Item>
            {#if !currentBot.archived_at}<Menu.Item onSelect={()=>botSettingsOpen=true}>{$t('bots.edit')}</Menu.Item>{/if}
          </Menu.Content></Menu.Root>
        </h1>
      {:else if title}
        <h1 class="mx-1 min-w-0 max-w-80">
          <button
            type="button"
            class="group flex w-full min-w-0 items-center gap-1.5 rounded-chip px-2 py-0.5 text-left text-sm font-normal text-heading focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
            title={$t('common.renameNamed', { name: title })}
            onclick={openRenameDialog}
          >
            <span class="min-w-0 truncate">{title}</span>
            <PencilSimpleIcon aria-hidden="true" class="hidden size-3.5 shrink-0 text-muted-foreground group-hover:block group-focus-visible:block" />
          </button>
        </h1>
      {/if}
    </div>
    {#if currentBot}{@render $topicCapsule?.(currentBot.name)}{/if}
  {/if}
</header>

{#if botSettingsOpen && botId && currentBot}
  <BotSettingsDialog bot={currentBot} onclose={() => { botSettingsOpen = false }} onsaved={() => {
    botSettingsOpen = false
  }} />
{/if}

<RenameSessionDialog
  bind:open={renameDialogOpen}
  {session}
  busy={renameBusy}
  error={renameError}
  onConfirm={(nextTitle) => void confirmRename(nextTitle)}
/>
