<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { Progress } from '$lib/components/ui/progress'
  import { initialLanguage, packFor } from '$lib/voice'
  import { baseAssets, packs } from '$lib/voice/models'
  import { createVoiceDownload, megabytes, packName, voiceActivity } from '$lib/voice/models.svelte'
  import type { VoiceComposer } from '../../features/chat/voiceComposer.svelte'

  let { voice }: { voice: VoiceComposer } = $props()
  const download = createVoiceDownload()
  const engineBytes = baseAssets.reduce((sum, file) => sum + file.bytes, 0)
  let selectedKey = $state<string>()
  const selected = $derived(packs.find(pack => pack.key === selectedKey) ?? voice.models?.languages[0] ?? packFor(initialLanguage(navigator.language))!)
  const size = $derived(engineBytes - (voice.models?.baseBytes ?? 0) +
    (voice.models?.languages.some(pack => pack.key === selected.key) ? 0 : selected.bytes))

  async function install() {
    if (await download.install(selected)) voice.closeSetup()
  }
</script>

<Dialog.Root open onOpenChange={open => { if (!open) voice.closeSetup() }}>
  <ResponsiveDialog mode="sheet" dismiss={voice.closeSetup} class="sm:max-w-sm">
    <Dialog.Header>
      <Dialog.Title>{$t('voice.setup')}</Dialog.Title>
      <Dialog.Description>{$t('voice.setupBody')}</Dialog.Description>
    </Dialog.Header>
    <div class="my-4 grid min-w-0 sm:my-0 gap-2 text-sm">
      <span class="font-medium">{$t('voice.choosePack')}</span>
      <ResponsiveSelect value={selected.key} onValueChange={key => { selectedKey = key; download.reset() }}
        label={$t('voice.choosePack')} triggerClass="w-full min-w-0" align="start" contentClass="w-(--bits-select-anchor-width)"
        options={packs} keyOf={pack => pack.key} labelOf={pack => packName(pack.languages)} disabled={download.active}>
        {#snippet trigger()}<span class="truncate">{packName(selected.languages)}</span>{/snippet}
        {#snippet option(pack)}<span class="break-words whitespace-normal">{packName(pack.languages)}</span>{/snippet}
      </ResponsiveSelect>
      {#if download.failed}
        <p role="alert" class="text-destructive">{$t('voice.downloadFailed')}</p>
      {:else if download.active && download.progress.total}
        <Progress aria-label={$t('voice.download')} value={download.progress.loaded} max={download.progress.total}/>
        <span class="tabular-nums text-muted-foreground">{megabytes(download.progress.loaded)} / {megabytes(download.progress.total)}</span>
      {/if}
    </div>
    <div class="flex justify-end gap-2">
      <Button type="button" variant="outline" onclick={voice.closeSetup}>{$t('common.cancel')}</Button>
      {#if !download.active}
        <Button type="button" disabled={!!voiceActivity.language} onclick={install}>
          {$t(download.failed ? 'common.retry' : 'voice.download')} · {megabytes(size)}
        </Button>
      {/if}
    </div>
  </ResponsiveDialog>
</Dialog.Root>
