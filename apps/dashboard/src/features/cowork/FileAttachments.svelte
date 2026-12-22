<script lang="ts">
  import { canPreviewImage } from '$lib/downloads/preview'
  import RemoteImageGallery from '../../components/chat/RemoteImageGallery.svelte'
  import FileAttachment from './FileAttachment.svelte'
  import { useCowork } from './context'
  import type { AttachmentSummary } from './types'

  let { teamId, files }: { teamId: string; files: AttachmentSummary[] } = $props()
  const access = useCowork()
  function isImage(file: AttachmentSummary) {
    return canPreviewImage({ size: file.size_bytes, media_type: file.content_type })
  }
  const images = $derived(files.filter(isImage)
    .map(file => ({ id: file.id, name: file.filename })))
</script>

<RemoteImageGallery files={images} read={(id, signal) => access.readFile(teamId, id, signal)}>
  {#snippet children(preview)}
    {#each files as file (file.id)}<FileAttachment image={isImage(file)} {file} {teamId} {preview} />{/each}
  {/snippet}
</RemoteImageGallery>
