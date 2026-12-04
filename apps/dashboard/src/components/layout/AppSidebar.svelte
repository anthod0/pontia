<script lang="ts">
  import ScheduleEntry from '../../features/schedules/ScheduleEntry.svelte'
  import { githubStar } from '$lib/githubStar.svelte'
  import StarPrompt from './StarPrompt.svelte'
  import { t as dashboardTranslator } from '$lib/i18n'
  import { useTranslator } from '$lib/i18n/context';
  import type { Snippet } from 'svelte'
  import { base } from '$app/paths'
  import GearIcon from 'phosphor-svelte/lib/GearIcon'
  import QuestionIcon from 'phosphor-svelte/lib/QuestionIcon'
  import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon'
  import { dashboardPath, dashboardRelativePath } from '$lib/dashboardRoutes'
  import { navigate } from '$lib/navigation'
  import { returnToLastPage } from '$lib/lastPage'
  import * as Sidebar from '$lib/components/ui/sidebar/index.js'
  import { shortcuts } from '$lib/shortcuts/store.svelte'
  import DeviceSessionList from './DeviceSessionList.svelte'
  import DeviceBotList from '../bots/DeviceBotList.svelte'
  import { isSettingsPath, isSettingsSectionActive, settingsSections } from '../settings/sections'

  let { teamEntry, groups, deviceSwitcher, onNewChat = () => void navigate('/'), onSettings = () => void navigate('/settings/common'), settingsDisabled = false, settingsScope, scheduleHandle, showSchedule = true, showBackToChat = false }: {
    teamEntry?: Snippet
    groups?: Snippet
    deviceSwitcher?: Snippet
    onNewChat?: () => void
    onSettings?: () => void
    settingsScope?: string
    settingsDisabled?: boolean
    scheduleHandle?: string
    showBackToChat?: boolean
    showSchedule?: boolean
  } = $props()
  const sidebar = Sidebar.useSidebar()
  let currentPath = $state(dashboardRelativePath())
  const settingsPath = $derived(isSettingsPath(currentPath))

  // Opens the Bot chat or Session chat last viewed on this device, else New Chat.
  function backToChat(): void {
    returnToLastPage()
    onNewChat()
  }

  function openSection(event: MouseEvent, path: string): void {
    event.preventDefault()
    if (settingsScope) void navigate(path, undefined, { scope: settingsScope })
    else void navigate(path)
  }
  const t = useTranslator()
</script>

<svelte:window onpopstate={() => { currentPath = dashboardRelativePath() }} />

<Sidebar.Root collapsible="icon">
  <Sidebar.Header class="group/brand relative h-20 shrink-0 flex-row items-center gap-2 px-4 py-0 md:h-14 md:gap-1 md:px-2">
    <div
      class="flex h-full min-w-0 flex-1 items-center gap-3 px-2 text-sm font-semibold text-heading group-data-[collapsible=icon]:px-0 group-data-[collapsible=icon]:group-hover/brand:invisible group-data-[collapsible=icon]:group-has-[:focus-visible]/brand:invisible"
    >
      <span class="flex size-8 shrink-0 items-center justify-center">
        <img src={`${base}/logo.svg`} alt="" class="size-8 shrink-0 object-contain" />
      </span>
      <span class="truncate group-data-[collapsible=icon]:hidden">Pontia</span>
    </div>
    <Sidebar.Trigger class="size-12 shrink-0 [&_svg:not([class*=size-])]:size-6 md:size-7 md:[&_svg:not([class*=size-])]:size-4 group-data-[collapsible=icon]:absolute group-data-[collapsible=icon]:inset-0 group-data-[collapsible=icon]:m-auto group-data-[collapsible=icon]:size-8 group-data-[collapsible=icon]:opacity-0 group-data-[collapsible=icon]:group-hover/brand:opacity-100 group-data-[collapsible=icon]:focus-visible:opacity-100" />
  </Sidebar.Header>
  <Sidebar.Separator class="mx-4 data-[orientation=horizontal]:w-auto group-data-[collapsible=icon]:mx-2" />
  <!-- The device stays in place; everything below it scrolls as one list. -->
  <div class="flex shrink-0 flex-col">
    {#if settingsPath || showBackToChat}
      <Sidebar.Group>
        <Sidebar.GroupContent>
          <Sidebar.Menu>
            <Sidebar.MenuItem>
              <Sidebar.MenuButton class="h-9 text-13 text-sidebar-foreground/70" tooltipContent={$dashboardTranslator('nav.backToChat')} onclick={backToChat}>
                <ArrowLeftIcon />
                <span>{$dashboardTranslator('nav.backToChat')}</span>
              </Sidebar.MenuButton>
            </Sidebar.MenuItem>
          </Sidebar.Menu>
        </Sidebar.GroupContent>
      </Sidebar.Group>
    {/if}
    {@render deviceSwitcher?.()}
  </div>
  <Sidebar.Content class="overflow-x-hidden overflow-y-auto group-data-[collapsible=icon]:overflow-y-auto">
    {#if settingsPath}
      <Sidebar.Group>
        <Sidebar.GroupLabel class="h-8 px-2">{$t('settings.title')}</Sidebar.GroupLabel>
        <Sidebar.GroupContent>
          <Sidebar.Menu aria-label={$t('settings.sections')}>
            {#each settingsSections.filter(section => !settingsDisabled || section.path === '/settings/shortcuts') as section (section.path)}
              {@const active = isSettingsSectionActive(section, currentPath)}
              <Sidebar.MenuItem>
                <Sidebar.MenuButton isActive={active} tooltipContent={$t(section.label)}>
                  {#snippet child({ props })}
                    <a {...props} href={settingsScope ? settingsScope + section.path : dashboardPath(section.path)} aria-current={active ? 'page' : undefined} onclick={(event) => openSection(event, section.path)}>
                      <section.icon />
                      <span>{$t(section.label)}</span>
                    </a>
                  {/snippet}
                </Sidebar.MenuButton>
              </Sidebar.MenuItem>
            {/each}
          </Sidebar.Menu>
        </Sidebar.GroupContent>
      </Sidebar.Group>
    {:else if groups}
      {@render groups()}
    {:else}
      <DeviceBotList />
      <DeviceSessionList {onNewChat} />
    {/if}
  </Sidebar.Content>
  <Sidebar.Footer>
    {#if (githubStar.pending || githubStar.thanks) && sidebar.open && !settingsPath}<StarPrompt />{/if}
    <Sidebar.Menu>
      {#if showSchedule}<ScheduleEntry handle={scheduleHandle} />{/if}
      {@render teamEntry?.()}
      <Sidebar.MenuItem>
        <Sidebar.MenuButton
          class="h-9 px-3 text-13"
          tooltipContent={$t('settings.title')}
          disabled={settingsDisabled}
          onclick={onSettings}
        >
          <GearIcon />
          <span>{$t('settings.title')}</span>
        </Sidebar.MenuButton>
        <Sidebar.MenuAction
          class="peer-data-[size=default]/menu-button:top-2 hidden md:flex"
          aria-label={$t('shortcuts.title')}
          title={shortcuts.label('showHelp') ? $t('shortcuts.withKeys', { keys: shortcuts.label('showHelp') }) : $t('shortcuts.title')}
          onclick={() => document.dispatchEvent(new CustomEvent('pontia:open-chat-shortcuts'))}
        >
          <QuestionIcon />
        </Sidebar.MenuAction>
      </Sidebar.MenuItem>
    </Sidebar.Menu>
  </Sidebar.Footer>
  <Sidebar.Rail />
</Sidebar.Root>
