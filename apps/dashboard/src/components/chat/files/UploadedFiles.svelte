<script lang="ts">
  import type { HTMLAttributes } from 'svelte/elements'
  import type { UploadedFile } from '$lib/uploads/message'
  import SharedFiles from './SharedFiles.svelte'

  let { files, sessionId, class: className, ...rest }: HTMLAttributes<HTMLDivElement> & {
    files: UploadedFile[]
    sessionId?: string
  } = $props()
</script>

<div class={['ml-auto w-fit max-w-full rounded-panel', className]} data-user-message-uploads {...rest}>
  {#if sessionId}
    <SharedFiles paths={[...new Set(files.map(file => file.path))]} {sessionId} />
  {:else}
    <ul class="rounded-panel bg-muted p-2.5 text-sm text-heading">
      {#each files as file}<li class="truncate" title={file.path}>{file.name}</li>{/each}
    </ul>
  {/if}
</div>
