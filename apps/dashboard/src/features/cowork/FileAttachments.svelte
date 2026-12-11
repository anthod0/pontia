<script lang="ts">
  import { FILE_PREVIEW_LIMIT, PREVIEW_TYPES } from '$lib/downloads/preview'
  import RemoteImageGallery from '../../components/chat/RemoteImageGallery.svelte'
  import FileAttachment from './FileAttachment.svelte'
  import { useCowork } from './context'
  import type { AttachmentSummary } from './types'

  let { teamId, files }: { teamId: string; files: AttachmentSummary[] } = $props()
  const access = useCowork()
  const images = $derived(files.filter(file => file.size_bytes <= FILE_PREVIEW_LIMIT && PREVIEW_TYPES.has(file.content_type))
    .map(file => ({ id: file.id, name: file.filename })))
</script>

<RemoteImageGallery files={images} read={(id, signal) => access.readFile(teamId, id, signal)}>
  {#snippet children(preview)}
    {#each files as file (file.id)}<FileAttachment {file} {teamId} {preview} />{/each}
  {/snippet}
</RemoteImageGallery>
