<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import { t } from '$lib/i18n';
  import { useDeviceRuntime } from '../../device/context';
  import FunnelIcon from 'phosphor-svelte/lib/FunnelIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js'
  import { cn } from '$lib/utils.js'
  import {headerButtonClass} from './SessionListHeading.svelte'
  const device = useDeviceRuntime()
  const { selectedWorkspaceId, sessionScope } = device.sidebarSessionFilter
  const workspacesQuery = device.workspaceQueries.createWorkspacesQuery()
  const selectedWorkspace = $derived(workspacesQuery.data?.find((workspace) => workspace.workspace_id === $selectedWorkspaceId))
  const filterApplied = $derived(Boolean($selectedWorkspaceId) || $sessionScope === 'all')
  const filterTitle = $derived([
    $sessionScope === 'active' ? $t('sessions.activeOnly') : $t('sessions.all'),
    $selectedWorkspaceId ? selectedWorkspace?.name || selectedWorkspace?.display_path || $selectedWorkspaceId : $t('workspaces.all'),
  ].join(' · '))
</script>
<DropdownMenu.Root>
  <DropdownMenu.Trigger
    class={cn(headerButtonClass, filterApplied && 'text-primary')}
    aria-label={$t('sessions.filter')}
    title={filterTitle}
  >
    <FunnelIcon weight={filterApplied ? 'fill' : 'regular'} />
  </DropdownMenu.Trigger>
  <DropdownMenu.Content aria-label={$t('sessions.filter')} side="bottom" align="start" class="max-h-96 w-72 overflow-y-auto">
    <DropdownMenu.Label>{$t('sessions.filterStatus')}</DropdownMenu.Label>
    <DropdownMenu.RadioGroup bind:value={$sessionScope}>
      <DropdownMenu.RadioItem value="active">{$t('sessions.activeOnly')}</DropdownMenu.RadioItem>
      <DropdownMenu.RadioItem value="all">{$t('sessions.all')}</DropdownMenu.RadioItem>
    </DropdownMenu.RadioGroup>
    <DropdownMenu.Separator />
    <DropdownMenu.Label>{$t('workspace.title')}</DropdownMenu.Label>
    <DropdownMenu.RadioGroup bind:value={$selectedWorkspaceId}>
      <DropdownMenu.RadioItem value="">{$t('workspaces.all')}</DropdownMenu.RadioItem>
      <DropdownMenu.Separator />
      {#each workspacesQuery.data ?? [] as workspace (workspace.workspace_id)}
        <DropdownMenu.RadioItem value={workspace.workspace_id}>
          <span class="min-w-0" title={workspace.canonical_path}>
            <span class="block truncate">{workspace.name || workspace.display_path}</span>
            {#if workspace.name}
              <span class="block truncate text-xs text-muted-foreground">{workspace.display_path}</span>
            {/if}
          </span>
        </DropdownMenu.RadioItem>
      {/each}
    </DropdownMenu.RadioGroup>
    {#if workspacesQuery.error}
      <ErrorToast message={$t('workspaces.loadFailedMessage')} />
      <DropdownMenu.Item onclick={() => void workspacesQuery.refetch()}>{$t('common.retry')}</DropdownMenu.Item>
    {:else if workspacesQuery.isPending}
      <LoadingRows compact />
    {:else if !workspacesQuery.data?.length}
      <p class="px-2 py-1 text-xs text-muted-foreground">{$t('workspaces.empty')}</p>
    {/if}
  </DropdownMenu.Content>
</DropdownMenu.Root>
