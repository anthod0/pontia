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
  import { Button } from '$lib/components/ui/button/index.js'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import FolderOpenIcon from 'phosphor-svelte/lib/FolderOpenIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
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
  const overlayButton = 'size-7 rounded-full bg-background/90 text-foreground shadow-sm hover:bg-background'
</script>

<svelte:window ononline={() => draft.reconnect()} />
<input bind:this={picker} type="file" class="hidden" aria-label={$t('files.selectUpload')} onchange={() => void selected()} />
{#if isMobileShell() && $draft.warning}<p role="status" class="px-3 pb-1 text-13 text-muted-foreground">{$draft.warning}</p>{/if}
{#if $draft.items.length}
  <AttachmentTray>
    {#each $draft.items as item (item.id)}
      {@const failed = item.status === 'failed'}
      <AttachmentTile name={displayName(item)} size={item.size} thumbnail={item.thumbnailUrl} secret={item.secret} {failed} {disabled} title={tooltip(item)} onremove={() => void draft.remove(item)}>
        {#if item.status === 'hashing'}
          <div class="absolute inset-0 grid place-items-center bg-background/60 backdrop-blur-[1px]">
            <CircleNotchIcon class="size-5 animate-spin text-foreground" role="status" aria-label={$t('files.checking')} />
          </div>
        {:else if item.status === 'uploading'}
          {@const value = percent(item)}
          <div class="absolute inset-0 grid place-items-center bg-background/60 backdrop-blur-[1px]" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={value} aria-label={$t('files.uploading', { name: displayName(item) })}>
            <svg viewBox="0 0 36 36" class="col-start-1 row-start-1 size-9 -rotate-90" aria-hidden="true">
              <circle cx="18" cy="18" r="15" fill="none" stroke-width="3" class="stroke-foreground/15" />
              <circle cx="18" cy="18" r="15" fill="none" stroke-width="3" stroke-linecap="round" class="stroke-primary transition-[stroke-dashoffset]" pathLength="100" stroke-dasharray="100" stroke-dashoffset={100 - value} />
            </svg>
            <span class="col-start-1 row-start-1 text-10 font-semibold tabular-nums leading-none">{value}%</span>
          </div>
        {:else if item.status === 'select' || failed}
          <div class={['absolute inset-0 flex items-center justify-center gap-1 rounded-item', failed ? 'bg-destructive/15 ring-1 ring-inset ring-destructive/70' : 'bg-background/60']}>
            {#if !item.recreate}
              <Button type="button" size="icon-sm" variant="ghost" class={overlayButton} {disabled} aria-label={$t('files.retryUpload', { name: displayName(item) })} title={$t('common.retry')} onclick={() => retry(item)}><ArrowClockwiseIcon class="size-3.5" weight="bold" /></Button>
              {#if !item.secret && !item.file}<Button type="button" size="icon-sm" variant="ghost" class={overlayButton} {disabled} aria-label={$t('files.selectNamed', { name: displayName(item) })} title={$t('files.select')} onclick={() => choose(item)}><FolderOpenIcon class="size-3.5" weight="bold" /></Button>{/if}
            {/if}
          </div>
          {#if failed}
            <span role="img" class={['absolute grid place-items-center rounded-full bg-background text-destructive', item.recreate ? 'inset-0 m-auto size-6' : 'bottom-1 left-1 size-4']} aria-label={$t('files.uploadFailedNamed', { name: displayName(item) })}><WarningCircleIcon class="size-full" weight="fill" /></span>
          {/if}
        {/if}
      </AttachmentTile>
    {/each}
  </AttachmentTray>
{/if}
