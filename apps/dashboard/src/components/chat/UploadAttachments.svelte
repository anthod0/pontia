<script lang="ts" module>
  import { t } from '$lib/i18n';
  // The inline and fullscreen composers render this component for the same draft; notify once per error.
  const notified = new Map<string, string>()
</script>

<script lang="ts">
  import AttachmentTray from './AttachmentTray.svelte'
  import AttachmentTile, { formatSize } from './AttachmentTile.svelte'
  import { toast } from 'svelte-sonner'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import UploadOverlay from './UploadOverlay.svelte'
  import { type UploadDraft, type UploadItem } from '$lib/uploads/draft'

  let { draft, disabled = false }: { draft: UploadDraft; disabled?: boolean } = $props()
  let picker: HTMLInputElement
  let resumeItem: UploadItem | undefined
  export function choose(item?: UploadItem) { resumeItem = item; picker.multiple = !item; picker.click() }
  $effect(() => {
    const { warning, items } = $draft
    if (!isMobileShell()) {
      notify('upload-warning', warning, () => toast.warning(warning!, { id: 'upload-warning', duration: 6000 }))
      for (const item of items)
        notify(`upload-error-${item.id}`, item.error, () => toast.error($t('files.uploadFailedNamed', { name: displayName(item) }), { id: `upload-error-${item.id}`, description: item.error, duration: 6000 }))
    }
  })
  function displayName(item: UploadItem) {
    return item.secret?.label ?? item.secret?.masked ?? item.name
  }
  function percent(item: UploadItem) {
    return item.size ? Math.floor((item.offset / item.size) * 100) : 0
  }
  function statusText(item: UploadItem) {
    if (item.status === 'complete') return $t('files.uploaded')
    if (item.status === 'hashing') return $t('files.checking')
    if (item.status === 'uploading') return `${percent(item)}%`
    if (item.status === 'select') return $t('files.resumeHint')
    return item.error ? `${$t('files.uploadFailed')}: ${item.error}` : $t('files.uploadFailed')
  }
  function tooltip(item: UploadItem) {
    if (item.secret) return `${[item.secret.label, item.secret.masked].filter(Boolean).join(' · ')}\n${statusText(item)}`
    return `${displayName(item)}\n${statusText(item)} · ${formatSize(item.size)}`
  }
  function retry(item: UploadItem) {
    if (item.secret || item.file || (item.record && item.status === 'failed')) void draft.retry(item)
    else choose(item)
  }
  function notify(key: string, message: string | null | undefined, show: () => void) {
    if (!message) { notified.delete(key); return }
    if (notified.get(key) === message) return
    notified.set(key, message)
    show()
  }
  async function selected() {
    const files = Array.from(picker.files ?? [])
    picker.value = ''
    if (resumeItem && files[0]) await draft.retry(resumeItem, files[0])
    else await draft.add(files)
    resumeItem = undefined
  }
</script>

<svelte:window ononline={() => draft.reconnect()} />
<input bind:this={picker} type="file" class="hidden" aria-label={$t('files.selectUpload')} onchange={() => void selected()} />
{#if isMobileShell() && $draft.warning}<p role="status" class="px-3 pb-1 text-13 text-muted-foreground">{$draft.warning}</p>{/if}
{#if $draft.items.length}
  <AttachmentTray images={$draft.items.flatMap(item => item.thumbnailUrl ? [{ name: displayName(item), src: item.thumbnailUrl }] : [])}>
    {#snippet children(preview)}
      {#each $draft.items as item (item.id)}
        {@const failed = item.status === 'failed'}
        <AttachmentTile name={displayName(item)} size={item.size} thumbnail={item.thumbnailUrl} onpreview={preview} secret={item.secret} {failed} {disabled} title={tooltip(item)} onremove={() => void draft.remove(item)}>
          <UploadOverlay name={displayName(item)} status={item.status} value={percent(item)} {disabled}
            onretry={item.recreate ? undefined : () => retry(item)}
            onselect={!item.secret && !item.file ? () => choose(item) : undefined} />
        </AttachmentTile>
      {/each}
    {/snippet}
  </AttachmentTray>
{/if}
