<script lang="ts">
  import { tick, type Component } from 'svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { t, currentLocale } from '$lib/i18n'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import ArrowUpIcon from 'phosphor-svelte/lib/ArrowUpIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import EyeIcon from 'phosphor-svelte/lib/EyeIcon'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  import HardDrivesIcon from 'phosphor-svelte/lib/HardDrivesIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import FolderStarIcon from 'phosphor-svelte/lib/FolderStarIcon'
  import FolderOpenIcon from 'phosphor-svelte/lib/FolderOpenIcon'
  import StarIcon from 'phosphor-svelte/lib/StarIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import { Skeleton } from '$lib/components/ui/skeleton/index.js'
  import * as Tooltip from '$lib/components/ui/tooltip/index.js'

  import { formatDateTime, formatRelativeTime } from '$lib/format'
  import { Input } from '$lib/components/ui/input/index.js'
  import { Badge } from '$lib/components/ui/badge/index.js'
  import * as Collapsible from '$lib/components/ui/collapsible/index.js'
  import type { WorkspaceView, WorkspaceRootView } from '../../../api/types'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import { createWorkspaceBrowser } from '../../../features/settings/workspaceBrowser.svelte'
  const browser = createWorkspaceBrowser()

  let filter = $state('')
  let initialized = false
  let renameInput = $state<HTMLInputElement | null>(null)
  let rootsList = $state<HTMLUListElement>()
  const enabled = $derived(browser.activeWorkspaces.filter(browser.canOpenWorkspace))
  const home = $derived(browser.workspaceRoots.find((root) => root.root_id === 'home')?.canonical_path)
  const query = $derived(filter.trim().toLowerCase())
  const matches = $derived(
    enabled.filter((workspace) =>
      [titleFor(workspace), workspace.canonical_path, displayPath(workspace)].some((value) =>
        value.toLowerCase().includes(query),
      ),
    ),
  )

  $effect(() => {
    if (initialized || browser.browserLoading || browser.browserLoadError) return
    initialized = true
    if (!browser.activeWorkspaces.length && browser.workspaceRoots.length)
      browser.openRoot(browser.workspaceRoots[0].root_id)
  })

  function titleFor(workspace: WorkspaceView) {
    return workspace.name || workspace.display_path.split('/').filter(Boolean).at(-1) || workspace.canonical_path
  }

  function displayPath(workspace: WorkspaceView) {
    const path = workspace.canonical_path
    return home && (path === home || path.startsWith(home + '/')) ? '~' + path.slice(home.length) : path
  }

  function rootCount(root: WorkspaceRootView) {
    return browser.activeWorkspaces.filter(({ availability, canonical_path }) => {
      if (availability.status === 'available') return availability.root_id === root.root_id
      const path = root.canonical_path
      return path && (canonical_path === path || canonical_path.startsWith(path === '/' ? '/' : path + '/'))
    }).length
  }

  async function browse(workspace?: WorkspaceView) {
    if (workspace) await browser.openWorkspace(workspace)
    else browser.openRoot(browser.workspaceRoots[0].root_id)
    if (workspace && browser.actionError) return
    await tick()
    rootsList?.querySelector('[aria-expanded="true"]')?.scrollIntoView?.({ block: 'center' })
  }

  async function rename(workspace: WorkspaceView) {
    browser.startRenamingWorkspace(workspace)
    browser.renamingWorkspaceName = workspace.name ?? ''
    await tick()
    renameInput?.select()
  }

  const panel = 'divide-y overflow-hidden rounded-panel border bg-card'
  const row = 'flex items-center gap-3 py-2 pl-4 pr-3'
  const pathClass = 'block truncate font-mono text-xs text-muted-foreground'
  const heading = 'mb-2 flex min-h-8 items-center gap-2 px-1 text-xs text-muted-foreground'
  interface ToolbarButton {
    label: string
    tooltip?: string
    icon: Component<{ class?: string }>
    class?: string
    pressed?: boolean
    disabled?: boolean
    onclick: () => void
  }
</script>

{#snippet toolbarButton(button: ToolbarButton)}
  <Tooltip.Root>
    <Tooltip.Trigger>
      {#snippet child({ props })}
        <Button
          {...props}
          size="icon-sm"
          variant="ghost"
          class={button.class}
          aria-label={button.label}
          aria-pressed={button.pressed}
          disabled={button.disabled}
          onclick={button.onclick}
        >
          <button.icon class="size-4" />
        </Button>
      {/snippet}
    </Tooltip.Trigger>
    <Tooltip.Content>{button.tooltip ?? button.label}</Tooltip.Content>
  </Tooltip.Root>
{/snippet}

{#snippet loadError(title: string, message: string, onretry: () => void)}
  <Empty.Root class="flex-1" role="alert">
    <Empty.Header>
      <Empty.Media variant="icon"><WarningCircleIcon class="text-destructive" /></Empty.Media>
      <Empty.Title>{title}</Empty.Title>
      <Empty.Description>{message}</Empty.Description>
    </Empty.Header>
    <Empty.Content>
      <Button size="sm" variant="outline" onclick={onretry}>
        <ArrowClockwiseIcon data-icon="inline-start" />{$t('common.retry')}
      </Button>
    </Empty.Content>
  </Empty.Root>
{/snippet}

<div class="mx-auto flex w-full max-w-[880px] flex-col gap-7 text-sm">
  {#if browser.browserLoadError}
    <div class="flex min-h-56 flex-col">
      {@render loadError(
        $t('workspaces.browserUnavailable'),
        browser.browserLoadError.message,
        () => void browser.refreshAll(),
      )}
    </div>
  {:else if browser.browserLoading}
    <div class="space-y-3 p-4" aria-label={$t('workspaces.loadingBrowser')}>
      <Skeleton class="h-8 w-full" />
      <Skeleton class="h-72 w-full" />
    </div>
  {:else if !browser.workspaceRoots.length}
    <Empty.Root class="min-h-56">
      <Empty.Header>
        <Empty.Media variant="icon"><FolderIcon /></Empty.Media>
        <Empty.Title>{$t('workspaces.noRoots')}</Empty.Title>
        <Empty.Description>
          {$t('workspaces.runPrefix')}
          <code class="rounded-tooltip bg-muted px-1 py-0.5 text-foreground">pontia init</code>
          {$t('workspaces.initSuffix')}
        </Empty.Description>
      </Empty.Header>
    </Empty.Root>
  {:else}
    {#if browser.actionError}<ErrorToast message={browser.actionError} />{/if}
    <div class="flex items-center justify-between gap-4 text-[length:var(--text-13)] text-muted-foreground">
      <p>{$t('workspaces.intro')}</p>
      <Button variant="ghost" size="sm" onclick={() => void browser.refreshAll()}>
        <ArrowClockwiseIcon />{$t('common.refresh')}
      </Button>
    </div>

    <section>
      <div class={heading}>
        <h2 class="font-semibold text-heading text-[length:var(--text-13)]">{$t('common.enabled')}</h2>
        <span class="mr-auto">{matches.length}</span>
        {#if enabled.length || filter}
          <div class="relative w-55 min-w-0">
            <MagnifyingGlassIcon class="pointer-events-none absolute top-2 left-2.5 size-3.5" />
            <Input
              type="search"
              class="h-7 pl-8 md:text-xs text-foreground"
              bind:value={filter}
              aria-label={$t('workspaces.filter')}
              placeholder={$t('workspaces.filter')}
            />
          </div>
        {/if}
        <Button size="sm" onclick={() => void browse()}><PlusIcon />{$t('workspaces.add')}</Button>
      </div>
      {#if matches.length}
        <ul class={panel} aria-label={$t('workspaces.active')}>
          {#each matches as workspace (workspace.workspace_id)}
            {@const title = titleFor(workspace)}
            <li class="{row} min-h-14 hover:bg-muted/55 focus-within:bg-muted/55">
              <FolderStarIcon weight="fill" class="size-4.5 shrink-0 text-primary" />
              {#if browser.renamingWorkspace?.workspace_id === workspace.workspace_id}
                <form
                  class="min-w-0 flex-1 space-y-1.5 py-1"
                  onsubmit={(event) => {
                    event.preventDefault()
                    void browser.confirmRenameWorkspace()
                  }}
                >
                  <div class="flex items-center gap-2">
                    <Input
                      bind:ref={renameInput}
                      bind:value={browser.renamingWorkspaceName}
                      aria-label={$t('workspaces.displayName')}
                      placeholder={workspace.canonical_path}
                      disabled={browser.savingRename}
                      onkeydown={(event) => {
                        if (event.key === 'Escape') browser.cancelRenamingWorkspace()
                      }}
                    />
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={browser.savingRename}
                      onclick={browser.cancelRenamingWorkspace}
                    >
                      {$t('common.cancel')}
                    </Button>
                    <Button type="submit" size="sm" disabled={browser.savingRename}>
                      {browser.savingRename ? $t('common.saving') : $t('common.save')}
                    </Button>
                  </div>
                  <p class="flex gap-2 text-xs text-muted-foreground">
                    <span class={pathClass}>{displayPath(workspace)}</span> · {$t('workspaces.clearNameHint')}
                  </p>
                  {#if browser.renameError}<ErrorToast message={browser.renameError} />{/if}
                </form>
              {:else}
                <button
                  type="button"
                  class="min-w-0 flex-1 text-left"
                  title={workspace.canonical_path}
                  aria-label={$t('workspaces.openNamed', { name: title })}
                  onclick={() => void browse(workspace)}
                >
                  <span class="block truncate text-heading">{title}</span>
                  <span class={pathClass}>{displayPath(workspace)}</span>
                </button>
                <div class="grid items-center justify-items-end text-xs text-muted-foreground">
                  <span class="usage col-start-1 row-start-1">
                    {#if workspace.last_used_at}
                      <time
                        datetime={workspace.last_used_at}
                        title={$t('workspaces.lastUsed', {
                          time: formatDateTime(workspace.last_used_at, $currentLocale),
                        })}
                      >
                        {formatRelativeTime(workspace.last_used_at, $currentLocale)}
                      </time>
                    {:else}{$t('workspaces.neverUsed')}{/if}
                  </span>
                  <div class="actions col-start-1 row-start-1 flex items-center gap-1">
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      aria-label={$t('workspaces.browseDirectory')}
                      title={$t('workspaces.browseDirectory')}
                      onclick={() => void browse(workspace)}
                    >
                      <FolderOpenIcon />
                    </Button>
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      aria-label={$t('workspaces.renameNamed', { name: title })}
                      title={$t('workspaces.rename')}
                      disabled={browser.savingRename}
                      onclick={() => void rename(workspace)}
                    >
                      <PencilSimpleIcon />
                    </Button>
                    <Button
                      size="xs"
                      variant="ghost"
                      aria-label={$t('workspaces.deactivateNamed', { name: title })}
                      title={$t('workspaces.removeRegistration')}
                      disabled={browser.actionsDisabled}
                      onclick={() => void browser.deleteRegisteredWorkspace(workspace.workspace_id)}
                    >
                      {$t('workspaces.deactivate')}
                    </Button>
                  </div>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <Empty.Root class="rounded-panel border border-solid bg-card">
          <Empty.Header>
            <Empty.Media variant="icon"><FolderStarIcon /></Empty.Media>
            <Empty.Title>{query ? $t('workspaces.noMatches') : $t('workspaces.noActive')}</Empty.Title>
            {#if !query}<Empty.Description>{$t('workspaces.activateHint')}</Empty.Description>{/if}
          </Empty.Header>
        </Empty.Root>
      {/if}
    </section>

    {#if browser.unavailableWorkspaces.length}
      <section>
        <div class={heading}>
          <WarningCircleIcon class="size-4 text-warning" />
          <h2 class="font-semibold text-heading text-[length:var(--text-13)]">{$t('workspaces.attention')}</h2>
          {browser.unavailableWorkspaces.length}
          <span class="ml-1">{$t('workspaces.attentionHint')}</span>
        </div>
        <ul class={panel} aria-label={$t('workspaces.unavailable')}>
          {#each browser.unavailableWorkspaces as workspace (workspace.workspace_id)}
            {@const title = titleFor(workspace)}
            <li class="{row} min-h-14 bg-warning/5">
              <WarningCircleIcon class="size-4.5 shrink-0 text-warning" />
              <div class="min-w-0 flex-1" title={workspace.canonical_path}>
                <div class="flex items-center gap-2">
                  <span class="truncate text-heading">{title}</span>
                  <Badge variant="warning">{browser.workspaceAvailabilityLabel(workspace.availability)}</Badge>
                </div>
                <span class={pathClass}>{displayPath(workspace)}</span>
              </div>
              <Button
                size="xs"
                variant="outline"
                aria-label={$t('workspaces.revokeNamed', { name: title })}
                disabled={browser.actionsDisabled}
                onclick={() => void browser.deleteRegisteredWorkspace(workspace.workspace_id)}
              >
                {$t('workspaces.unregister')}
              </Button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    <section>
      <div class={heading}>
        <h2 class="font-semibold text-heading text-[length:var(--text-13)]">{$t('workspaces.roots')}</h2>
        {browser.workspaceRoots.length}
        <span class="ml-1">{$t('workspaces.rootsHint')}</span>
      </div>
      <ul class={panel} aria-label={$t('workspaces.workspaceRoots')} bind:this={rootsList}>
        {#each browser.workspaceRoots as root (root.root_id)}
          {@const open = browser.view === 'directory' && browser.rootId === root.root_id}
          {@const count = rootCount(root)}
          {@const action = $t(open ? 'workspaces.collapse' : 'workspaces.browse')}
          <li>
            <Collapsible.Root
              {open}
              onOpenChange={(next) =>
                next ? browser.openRoot(root.root_id) : browser.navigate({ view: 'active' })}
            >
              <div class="{row} {open ? 'bg-muted/55' : ''}">
                <HardDrivesIcon class="size-4.5 shrink-0 text-muted-foreground" />
                <div class="min-w-0 flex-1">
                  <div class="truncate text-heading">{root.label}</div>
                  <div class={pathClass} title={root.canonical_path ?? undefined}>
                    {root.canonical_path ?? $t('workspaces.rootUnavailable')}
                  </div>
                </div>
                {#if count}<span class="text-xs text-muted-foreground">
                    {$t('workspaces.count', { count })}
                  </span>{/if}
                <Collapsible.Trigger>
                  {#snippet child({ props })}
                    <Button
                      {...props}
                      variant={open ? 'outline' : 'ghost'}
                      size="sm"
                      aria-label={action + ' ' + root.label}
                    >
                      {action}
                      {#if open}<CaretDownIcon />{:else}<CaretRightIcon />{/if}
                    </Button>
                  {/snippet}
                </Collapsible.Trigger>
              </div>
              <Collapsible.Content class="border-t pt-2 pr-3 pb-3 pl-11">
                {#if open}{@render directory()}{/if}
              </Collapsible.Content>
            </Collapsible.Root>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>

{#snippet directory()}
  <Tooltip.Provider delayDuration={300}>
    <div class="flex items-center gap-1 mb-1">
      {@render toolbarButton({
        label: $t('workspaces.parentDirectory'),
        disabled: browser.parentPath === null,
        onclick: () => browser.openPath(browser.parentPath ?? ''),
        icon: ArrowUpIcon,
      })}
      <nav aria-label={$t('workspaces.currentPath')} class="min-w-0 flex-1">
        <ol class="flex min-w-0 items-center overflow-x-auto rounded-item px-1 py-0.5 whitespace-nowrap">
          {#each browser.breadcrumbs as crumb, index (crumb.path)}
            {#if index > 0}<li aria-hidden="true">
                <CaretRightIcon class="size-3 text-muted-foreground" />
              </li>{/if}
            <li>
              <button
                type="button"
                class="flex h-6 items-center gap-1.5 rounded-tooltip px-1.5 hover:bg-background aria-[current=page]:font-medium aria-[current=page]:text-foreground text-muted-foreground"
                aria-current={index === browser.breadcrumbs.length - 1 ? 'page' : undefined}
                title={index === 0 ? (browser.selectedRoot?.canonical_path ?? undefined) : undefined}
                onclick={() => browser.openPath(crumb.path)}
              >
                {#if index === 0}<HardDrivesIcon class="size-3.5" aria-hidden="true" />{/if}
                {crumb.label}
              </button>
            </li>
          {/each}
        </ol>
      </nav>
      {@render toolbarButton({
        label: $t('workspaces.showHidden'),
        tooltip: browser.showHiddenDirectories
          ? $t('workspaces.hideHiddenDirectories')
          : $t('workspaces.showHiddenDirectories'),
        pressed: browser.showHiddenDirectories,
        class: 'text-muted-foreground aria-pressed:text-foreground',
        onclick: () => {
          browser.showHiddenDirectories = !browser.showHiddenDirectories
        },
        icon: browser.showHiddenDirectories ? EyeIcon : EyeSlashIcon,
      })}

      {#if browser.listing}
        {@const listing = browser.listing}
        {#if browser.currentWorkspace}
          <Badge variant="success"><CheckIcon />{$t('common.enabled')}</Badge>
        {:else}
          <Button
            variant="outline"
            size="sm"
            disabled={browser.actionsDisabled}
            onclick={() => void browser.togglePath(listing.path, null)}
          >
            <StarIcon />{browser.registeringPath === browser.listing.path
              ? $t('workspaces.activating')
              : $t('workspaces.activateCurrent')}
          </Button>
        {/if}
      {/if}
    </div>
  </Tooltip.Provider>
  {#if browser.listing?.warnings.length}<div class="px-3 pt-2 text-xs text-muted-foreground">
      {browser.listing.warnings.join(' · ')}
    </div>{/if}
  {#if browser.entriesQuery.isFetching && !browser.listing}
    <div class="space-y-1 p-2">
      <Skeleton class="h-8 w-full" /><Skeleton class="h-8 w-full" /><Skeleton class="h-8 w-full" />
    </div>
  {:else if browser.entriesQuery.error}
    {@render loadError(
      $t('workspaces.cannotOpen'),
      browser.entriesQuery.error.message,
      () => void browser.retryDirectory(),
    )}
  {:else if browser.listing && browser.visibleEntries.length}
    <ul aria-label={$t('workspaces.directories')}>
      {#each browser.visibleEntries as entry (entry.path)}
        {@const entryWorkspace = browser.workspaceForEntry(entry)}
        <li class="relative flex items-center gap-2 rounded-item pr-1 hover:bg-muted">
          <button
            type="button"
            class="flex h-9 min-w-0 flex-1 items-center gap-2 rounded-item px-2 text-left after:absolute after:inset-0"
            aria-label={$t('workspaces.openDirectoryNamed', { name: entry.name })}
            onclick={() => browser.openPath(entry.path)}
          >
            {#if entry.is_workspace}<FolderStarIcon
                weight="fill"
                class="size-4.5 shrink-0 text-primary"
                aria-hidden="true"
              />{:else}<FolderIcon
                weight="fill"
                class="size-4.5 shrink-0 text-muted-foreground/70"
                aria-hidden="true"
              />{/if}
            <span class="truncate">{entry.name}</span>
            {#if entryWorkspace?.name && entryWorkspace.name !== entry.name}
              <span class="truncate text-xs text-muted-foreground">{entryWorkspace.name}</span>
            {/if}
          </button>

          {#if entry.is_workspace || entryWorkspace}
            <Badge variant="success"><CheckIcon />{$t('common.enabled')}</Badge>
          {:else}
            <div class="actions relative">
              <Button
                size="xs"
                variant="outline"
                aria-label={$t('workspaces.activateNamed', { name: entry.name })}
                disabled={browser.actionsDisabled}
                onclick={() => void browser.togglePath(entry.path, null)}
              >
                {browser.registeringPath === entry.path ? $t('workspaces.activating') : $t('workspaces.activate')}
              </Button>
            </div>
          {/if}
          <CaretRightIcon class="size-3.5 text-muted-foreground" />
        </li>
      {/each}
    </ul>
    {#if browser.hiddenEntryCount}
      <p class="px-2 pt-1.5 text-xs text-muted-foreground">
        {$t('workspaces.hiddenCount', { count: browser.hiddenEntryCount })}
      </p>
    {/if}
  {:else if browser.listing}
    <Empty.Root class="flex-1">
      <Empty.Header>
        <Empty.Media variant="icon"><FolderOpenIcon /></Empty.Media><Empty.Title>
          {$t('workspaces.noSubdirectories')}
        </Empty.Title><Empty.Description>
          {browser.hiddenEntryCount
            ? $t('workspaces.hiddenCount', { count: browser.hiddenEntryCount })
            : $t('workspaces.emptyDirectory')}
        </Empty.Description>
      </Empty.Header>
    </Empty.Root>
  {/if}
{/snippet}

<style>
  .usage {
    display: none;
  }
  @media (hover: hover) and (pointer: fine) {
    li:not(:hover):not(:focus-within) .actions {
      opacity: 0;
      pointer-events: none;
    }
    li:not(:hover):not(:focus-within) .usage {
      display: block;
    }
  }
</style>
