<script lang="ts">
  import SharedFiles from '../../src/components/chat/files/SharedFiles.svelte'
  import FilePreviewPanel from '../../src/components/chat/FilePreviewPanel.svelte'
  import { provideFilePreviewNavigator, type FilePreviewTarget } from '../../src/components/chat/filePreviewContext'
  let { paths, allSharedFiles = false, sessionId = "main", highlighted = null }: { paths: string[]; allSharedFiles?: boolean; sessionId?: string; highlighted?: string | null } = $props()
  let preview = $state.raw<FilePreviewTarget | null>(null)
  provideFilePreviewNavigator({ get allSharedFiles() { return allSharedFiles }, open: target => { preview = target } })
</script>

<SharedFiles {paths} {sessionId} {highlighted} />
{#if preview}
  <aside aria-label="Preview panel"><FilePreviewPanel target={preview} onclose={() => { preview = null }} /></aside>
{/if}
