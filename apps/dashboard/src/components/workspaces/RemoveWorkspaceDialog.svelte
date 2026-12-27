<script lang="ts">
  import * as Alert from '$lib/components/ui/alert-dialog'
  import { t } from '$lib/i18n'
  import type { createWorkspaceBrowser } from '../../features/settings/workspaceBrowser.svelte'
  let { browser }: { browser: ReturnType<typeof createWorkspaceBrowser> } = $props()
</script>

{#if browser.removingWorkspace}
  {@const workspace = browser.removingWorkspace}
  <Alert.Root open onOpenChange={(open) => { if (!open) browser.requestRemoval(null) }}>
    <Alert.Content>
      <Alert.Header>
        <Alert.Title class="wrap-anywhere">{$t('workspaces.removeRegistration')} · {workspace.name || workspace.display_path}</Alert.Title>
        <Alert.Description>{$t('workspaces.intro')}</Alert.Description>
      </Alert.Header>
      <Alert.Footer>
        <Alert.Cancel>{$t('common.cancel')}</Alert.Cancel>
        <Alert.Action variant="destructive" onclick={() => void browser.deleteRegisteredWorkspace(workspace.workspace_id)}>{$t('workspaces.unregister')}</Alert.Action>
      </Alert.Footer>
    </Alert.Content>
  </Alert.Root>
{/if}
