<script lang="ts">
  import type { Snippet } from 'svelte'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon'
  import ImageIcon from 'phosphor-svelte/lib/ImageIcon'
  import DownloadSimpleIcon from 'phosphor-svelte/lib/DownloadSimpleIcon'
  import { t } from '$lib/i18n'
  import { isImagePath } from '$lib/downloads/localFilePath'
  import { canPreviewFile } from '../../../../components/chat/fileKind'
  import { messageSource } from '../../../../components/chat/filePreviewContext'
  import LocalPathOpener from '../../../../components/chat/LocalPathOpener.svelte'

  let { sessionId, href, path, anchor = null, title, children: linkContent }: {
    sessionId: string
    href: string
    path: string
    anchor?: string | null
    title?: string | null
    children?: Snippet
  } = $props()

  const name = $derived(path.slice(path.lastIndexOf('/') + 1) || '/')
  const folder = $derived(href.split(/[?#]/, 1)[0].endsWith('/'))
  const image = $derived(!folder && isImagePath(path))
  const previewable = $derived(folder || image || canPreviewFile(name))
</script>

<LocalPathOpener {sessionId}>
  {#snippet children(openPath)}
    <a
      {href}
      class="cursor-pointer select-text pr-[18px] align-baseline font-normal whitespace-normal underline"
      title={title || path}
      aria-label={$t(image ? 'files.enlargeNamed' : previewable ? 'files.previewNamed' : 'files.downloadNamed', { name })}
      onclick={(event) => {
        event.preventDefault()
        openPath(path, anchor, undefined, messageSource(event.currentTarget).messageId)
      }}
    >
      {@render linkContent?.()}<span class="relative select-none" aria-hidden="true">{'\u2060'}{#if folder}<FolderIcon class="absolute bottom-0.5 left-1 size-3.5" />{:else if image}<ImageIcon class="absolute bottom-0.5 left-1 size-3.5" />{:else if !previewable}<DownloadSimpleIcon class="absolute bottom-0.5 left-1 size-3.5" />{:else}<FileTextIcon class="absolute bottom-0.5 left-1 size-3.5" />{/if}</span>
    </a>
  {/snippet}
</LocalPathOpener>
