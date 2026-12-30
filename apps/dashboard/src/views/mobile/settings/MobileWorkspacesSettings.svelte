<script lang="ts">
  import RemoveWorkspaceDialog from '../../../components/workspaces/RemoveWorkspaceDialog.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import { useMobileHeader } from '../../../shell/mobile/header'
  import MobileSwipeRow from '$lib/mobile/MobileSwipeRow.svelte'
  import { t } from '$lib/i18n'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { Button } from '$lib/components/ui/button'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import ArrowUpIcon from 'phosphor-svelte/lib/ArrowUpIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import FolderStarIcon from 'phosphor-svelte/lib/FolderStarIcon'
  import EyeIcon from 'phosphor-svelte/lib/EyeIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import RenameWorkspaceDialog from '../../../components/workspaces/RenameWorkspaceDialog.svelte'
  import { createWorkspaceBrowser } from '../../../features/settings/workspaceBrowser.svelte'
  import type { WorkspaceView } from '../../../api/types'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'

  const browser = createWorkspaceBrowser()
  const { action } = useMobileHeader()
  const stack = useMobileStack()!
  let target = $state<WorkspaceView | null>(null)
  let menuOpen = $state(false)
  function menu(workspace: WorkspaceView) {
    target = workspace
    menuOpen = true
  }
  $effect(() => {
    action.set(toolbar)
    return () => action.set(null)
  })
</script>

<RemoveWorkspaceDialog {browser} />

{#snippet toolbar()}
  <Button
    size="icon"
    variant="ghost"
    aria-label={$t('common.refresh')}
    onclick={() => browser.refreshAll()}><ArrowClockwiseIcon /></Button
  >
  {#if browser.workspaceRoots.length && browser.view !== 'directory'}
    <button class="mobile-icon mobile-glass" aria-label={$t('workspaces.add')} onclick={() => browser.openRoot(browser.workspaceRoots[0].root_id)}><PlusIcon /></button>
  {/if}
{/snippet}
{#if browser.browserLoadError}
  <ErrorToast message={browser.browserLoadError} />
  <Button onclick={() => browser.refreshAll()}>{$t('common.retry')}</Button>
{:else if browser.browserLoading}
  <LoadingRows />
{:else}
  {#if !browser.workspaceRoots.length}<p class="py-3">{$t('workspaces.noRoots')}<br />{$t('workspaces.runPrefix')} <code>pontia init</code> {$t('workspaces.initSuffix')}</p>{/if}
  <nav class="mb-3 flex gap-5 overflow-x-auto border-b" aria-label={$t('workspaces.browserLocations')}>
    <button
      class="location"
      aria-pressed={browser.view === 'active'}
      onclick={() => browser.navigate({ view: 'active' })}>{$t('common.active')}</button
    >
    <button
      class="location"
      aria-pressed={browser.view === 'unavailable'}
      onclick={() => browser.navigate({ view: 'unavailable' })}>{$t('workspaces.unavailable')}</button
    >
    {#each browser.workspaceRoots as root (root.root_id)}<button
        class="location"
        aria-pressed={browser.view === 'directory' && browser.rootId === root.root_id}
        onclick={() => browser.openRoot(root.root_id)}>{root.label}</button
      >{/each}
  </nav>
  {#if browser.actionError}<ErrorToast message={browser.actionError} />{/if}
  {#if browser.view === 'active'}
    {#each browser.activeWorkspaces.filter(browser.canOpenWorkspace) as workspace (workspace.workspace_id)}
      <MobileSwipeRow width={160} onhold={() => menu(workspace)}>
        {#snippet actions()}
          <button
            class="flex-1 bg-muted"
            onclick={() => browser.startRenamingWorkspace(workspace)}>{$t('workspaces.rename')}</button
          >
          <button
            class="flex-1 bg-destructive text-destructive-foreground"
            disabled={browser.actionsDisabled}
            onclick={() => browser.requestRemoval(workspace)}>{$t('workspaces.deactivate')}</button
          >
        {/snippet}
        <div class="flex min-h-14 items-center border-b border-foreground/6 bg-surface dark:border-foreground/7">
          <button class="flex min-w-0 flex-1 py-2.5" onclick={() => void browser.openWorkspace(workspace)}>
            <span class="min-w-0 text-left"
              ><strong class="block truncate">{workspace.name ?? workspace.display_path}</strong><small
                class="block truncate font-mono">{workspace.canonical_path}</small
              ></span
            >
          </button>
          <button
            class="mobile-icon"
            aria-label={workspace.name ?? workspace.display_path}
            onclick={() => menu(workspace)}><DotsThreeVerticalIcon /></button
          >
        </div>
      </MobileSwipeRow>
    {:else}<p class="py-8 text-center text-sm text-muted-foreground">{$t('workspaces.noActive')}</p>{/each}
  {:else if browser.view === 'unavailable'}
    {#each browser.unavailableWorkspaces as workspace (workspace.workspace_id)}
      <div class="mobile-row">
        <div class="min-w-0 flex-1">
          <p class="truncate">{workspace.name ?? workspace.display_path}</p>
          <small>{browser.workspaceAvailabilityLabel(workspace.availability)}</small>
        </div>
        <button class="mobile-icon" aria-label={workspace.name ?? workspace.display_path} onclick={() => menu(workspace)}><DotsThreeVerticalIcon /></button>
      </div>
    {:else}<p class="py-8 text-center text-sm text-muted-foreground">{$t('workspaces.noneUnavailable')}</p>{/each}
  {:else}
    <div class="rounded-panel border bg-card px-3">
      <div class="flex items-center gap-2 border-b py-1">
        <button
          class="mobile-icon disabled:opacity-40"
          disabled={browser.parentPath === null}
          aria-label={$t('workspaces.parentDirectory')}
          onclick={() => browser.openPath(browser.parentPath ?? '')}><ArrowUpIcon /></button
        >
        <nav
          class="flex flex-1 overflow-x-auto whitespace-nowrap font-mono text-xs"
          aria-label={$t('workspaces.currentPath')}
        >
          {#each browser.breadcrumbs as crumb (crumb.path)}<button
              class="min-h-11 px-1"
              onclick={() => browser.openPath(crumb.path)}>{crumb.label}/</button
            >{/each}
        </nav>
        <button
          class="mobile-icon"
          aria-label={$t('workspaces.showHidden')}
          class:text-primary={browser.showHiddenDirectories}
          aria-pressed={browser.showHiddenDirectories}
          onclick={() => (browser.showHiddenDirectories = !browser.showHiddenDirectories)}
          ><EyeIcon /></button
        >
      </div>
      {#if browser.entriesQuery.isError}<ErrorToast message={browser.entriesQuery.error} />
        <Button onclick={() => browser.retryDirectory()}>{$t('common.retry')}</Button>
      {:else if browser.listing}
        {#each browser.listing.warnings as warning (warning)}<p>{warning}</p>{/each}
        {#each browser.visibleEntries as entry (entry.path)}
          <div class="mobile-row py-1">
            <button class="flex min-h-11 min-w-0 flex-1 items-center gap-3 text-left" onclick={() => browser.openPath(entry.path)}
              >{#if entry.is_workspace}<FolderStarIcon class="shrink-0 text-primary" />{:else}<FolderIcon class="shrink-0 text-muted-foreground" />{/if}
              <span class="truncate">{entry.name}</span></button
            >
            <Button
              variant="secondary"
              class="h-11 rounded-item px-3"
              disabled={browser.actionsDisabled}
              onclick={() => browser.togglePath(entry.path, browser.workspaceForEntry(entry))}
              >{$t(entry.is_workspace ? 'workspaces.deactivate' : 'workspaces.activate')}</Button
            >
          </div>
        {:else}<p class="py-8 text-center text-sm text-muted-foreground">{$t('workspaces.noSubdirectories')}</p>{/each}
        <div class="sticky bottom-0 flex items-center gap-2 rounded-b-panel bg-card py-3">
          <span class="min-w-0 flex-1 truncate font-mono text-xs">{browser.listing.canonical_path}</span><Button
            disabled={browser.actionsDisabled}
            class="h-11 rounded-item px-3"
            onclick={() => browser.listing && browser.togglePath(browser.listing.path, browser.currentWorkspace)}
            >{$t(browser.currentWorkspace ? 'workspaces.deactivateCurrent' : 'workspaces.activateCurrent')}</Button
          >
        </div>
      {:else}<LoadingRows />{/if}
    </div>
  {/if}
{/if}
<Sheet.Root bind:open={menuOpen}
  ><BottomSheet dismiss={() => (menuOpen = false)} aria-describedby={undefined}>
    <Sheet.Title>{target?.name ?? target?.display_path}</Sheet.Title>
    {#if target}{@const workspace = target}
      {#if browser.canOpenWorkspace(workspace)}<button class="mobile-row" onclick={() => stack.back(() => browser.startRenamingWorkspace(workspace))}
        >{$t('workspaces.rename')}</button>{/if}
      <button
        class="mobile-row text-destructive"
        disabled={browser.actionsDisabled}
        onclick={() => stack.back(() => browser.requestRemoval(workspace))}
        >{$t(browser.canOpenWorkspace(workspace) ? 'workspaces.deactivate' : 'workspaces.revoke')}</button
      >
    {/if}
  </BottomSheet></Sheet.Root
>
<RenameWorkspaceDialog {browser} />

<style>
  .location {
    position: relative;
    flex: none;
    min-height: 44px;
    color: var(--muted-foreground);
    font-size: var(--text-15);
    font-weight: 500;
  }
  .location[aria-pressed='true'] {
    color: var(--heading);
    font-weight: 600;
  }
  .location[aria-pressed='true']::after {
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    background: var(--primary);
    content: '';
  }
</style>
