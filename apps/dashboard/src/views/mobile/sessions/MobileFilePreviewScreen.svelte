<script lang="ts">
  import { t } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import type { FilePreviewTarget } from '../../../components/chat/filePreviewContext'
  import FilePreviewPanel from '../../../components/chat/FilePreviewPanel.svelte'
  import MobileFilePreviewScreen from './MobileFilePreviewScreen.svelte'
  let { target, remember, restore }: {
    target: FilePreviewTarget
    remember: (file: FilePreviewTarget) => void
    restore?: (file: FilePreviewTarget) => void
  } = $props()
  const stack = useMobileStack()!
  let child = $state.raw<FilePreviewTarget>()
  function openFile(next: FilePreviewTarget) {
    child = next
    remember(next)
    stack.open({ dismiss: () => restore?.(target), title: next.inspection?.kind === 'directory' ? $t('files.folderPreview') : next.path, content: nested })
  }
</script>

{#snippet nested()}{#if child}<MobileFilePreviewScreen target={child} {remember} {restore} />{/if}{/snippet}
<div class="flex h-full min-w-0 flex-col">
  <FilePreviewPanel {target} {openFile} onclose={() => stack.back()} />
</div>
