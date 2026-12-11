<script lang="ts">
  import { useTranslator } from '$lib/i18n/context'
  import type { UploadItem } from '$lib/uploads/draft'
  import { Button } from '$lib/components/ui/button/index.js'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import FolderOpenIcon from 'phosphor-svelte/lib/FolderOpenIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'

  const t = useTranslator()

  let { name, status, value, disabled = false, onretry, onselect }: {
    name: string
    status: UploadItem['status']
    value: number
    disabled?: boolean
    onretry?: () => void
    onselect?: () => void
  } = $props()
  const failed = $derived(status === 'failed')
  const overlayButton = 'pointer-events-auto size-7 rounded-full bg-background/90 text-foreground shadow-sm hover:bg-background'
</script>

{#if status === 'hashing'}
  <div class="pointer-events-none absolute inset-0 grid place-items-center bg-background/60 backdrop-blur-[1px]">
    <CircleNotchIcon class="size-5 animate-spin text-foreground" role="status" aria-label={$t('files.checking')} />
  </div>
{:else if status === 'uploading'}
  <div class="pointer-events-none absolute inset-0 grid place-items-center bg-background/60 backdrop-blur-[1px]" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={value} aria-label={$t('files.uploading', { name })}>
    <svg viewBox="0 0 36 36" class="col-start-1 row-start-1 size-9 -rotate-90" aria-hidden="true">
      <circle cx="18" cy="18" r="15" fill="none" stroke-width="3" class="stroke-foreground/15" />
      <circle cx="18" cy="18" r="15" fill="none" stroke-width="3" stroke-linecap="round" class="stroke-primary transition-[stroke-dashoffset]" pathLength="100" stroke-dasharray="100" stroke-dashoffset={100 - value} />
    </svg>
    <span class="col-start-1 row-start-1 text-10 font-semibold tabular-nums leading-none">{value}%</span>
  </div>
{:else if status === 'select' || failed}
  <div class={['pointer-events-none absolute inset-0 flex items-center justify-center gap-1 rounded-item', failed ? 'bg-destructive/15 ring-1 ring-inset ring-destructive/70' : 'bg-background/60']}>
    {#if onretry}
      <Button type="button" size="icon-sm" variant="ghost" class={overlayButton} {disabled} aria-label={$t('files.retryUpload', { name })} title={$t('common.retry')} onclick={onretry}><ArrowClockwiseIcon class="size-3.5" weight="bold" /></Button>
      {#if onselect}<Button type="button" size="icon-sm" variant="ghost" class={overlayButton} {disabled} aria-label={$t('files.selectNamed', { name })} title={$t('files.select')} onclick={onselect}><FolderOpenIcon class="size-3.5" weight="bold" /></Button>{/if}
    {/if}
  </div>
  {#if failed}
    <span role="img" class={['pointer-events-none absolute grid place-items-center rounded-full bg-background text-destructive', !onretry ? 'inset-0 m-auto size-6' : 'bottom-1 left-1 size-4']} aria-label={$t('files.uploadFailedNamed', { name })}><WarningCircleIcon class="size-full" weight="fill" /></span>
  {/if}
{/if}
