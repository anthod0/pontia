<script lang="ts">
  import { onDestroy } from 'svelte'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { baseAssets, packs, type Asset } from '$lib/voice/models'
  import { toast } from 'svelte-sonner'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import { t, number } from '$lib/i18n'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import * as Item from '$lib/components/ui/item'
  import { Progress } from '$lib/components/ui/progress'
  import { clearVoiceModels, deleteVoicePack, downloadVoiceModels, initialLanguage, listVoiceModels, packFor, supportsVoiceInput } from '$lib/voice'
  import { inUse, megabytes, packName, voiceActivity } from '$lib/voice/models.svelte'

  const supported = supportsVoiceInput()
  let models = $state.raw<Awaited<ReturnType<typeof listVoiceModels>>>()
  let busy = $state(false)
  let confirming = $state(false)
  let failed = $state(false)
  const download = $derived(voiceActivity.download)

  const engineBytes = baseAssets.reduce((sum, file) => sum + file.bytes, 0)
  let selectedKey = $state(supported ? packFor(initialLanguage(navigator.language))?.key : undefined)
  const available = $derived(packs.filter(pack => !models?.languages.some(item => item.key === pack.key)))
  const selected = $derived(available.find(pack => pack.key === selectedKey) ?? available[0])
  let controller = $state<AbortController>()
  let progress = $state({ loaded: 0, total: 0 })
  let target = $state.raw<Asset>()
  let downloadFailed = $state(false)
  const blocked = $derived(busy || !!voiceActivity.language || !!download || !!controller)

  onDestroy(() => controller?.abort())

  async function install(pack?: Asset) {
    if (blocked) return
    target = pack
    downloadFailed = false
    progress = { loaded: 0, total: 0 }
    const request = new AbortController()
    controller = request
    try {
      await downloadVoiceModels(pack, request.signal, (loaded, total) => {
        progress = { loaded, total }
      })
    } catch {
      downloadFailed = !request.signal.aborted
    } finally {
      controller = undefined
      voiceActivity.revision++
    }
  }

  $effect(() => {
    if (!supported) return
    void voiceActivity.revision
    let current = true
    void listVoiceModels().then(result => {
      if (current) {
        models = result
        failed = false
      }
    }, () => { if (current) failed = true })
    return () => { current = false }
  })

  async function remove(pack?: NonNullable<typeof models>['languages'][number]) {
    if (controller || busy || (pack ? inUse(pack.key) : voiceActivity.language || download)) return
    downloadFailed = false
    busy = true
    try {
      if (pack) {
        if (await deleteVoicePack(pack.key)) {
          toast.success($t('voice.packDeleted', { language: packName(pack.languages), size: megabytes(pack.bytes) }))
        }
      } else await clearVoiceModels()
    } catch {
      toast.error($t('voice.cacheError'))
    } finally {
      busy = false
      voiceActivity.revision++
    }
  }
</script>

{#if supported}
  <section class="space-y-4 text-sm" aria-labelledby="voice-title">
    <h2 id="voice-title" class="font-semibold text-heading">{$t('voice.start')}</h2>
    <Item.Root class="px-0" size="sm">
      <Item.Content>
        <Item.Title>{$t('voice.settingsRow')}</Item.Title>
      </Item.Content>
    </Item.Root>
    {#if failed}
      <p role="alert">{$t('voice.cacheError')}</p>
      <Button variant="outline" size="sm" onclick={() => voiceActivity.revision++}>{$t('common.retry')}</Button>
    {:else if models}
      {@const total = megabytes(models.totalBytes)}
      <div class="flex items-center justify-between gap-2">
        <h3 class="font-medium">{$t('voice.packs')}{#if models.totalBytes}{' · '}{$t('voice.packsTotal', { size: total })}{/if}</h3>
        {#if models.totalBytes}
          <AlertDialog.Root bind:open={confirming}>
            <AlertDialog.Trigger class={buttonVariants({ variant: 'outline', size: 'sm' })} disabled={blocked}>{$t('voice.clearAll')}</AlertDialog.Trigger>
            <AlertDialog.Content>
              <AlertDialog.Header>
                <AlertDialog.Title>{$t('voice.clearTitle')}</AlertDialog.Title>
                <AlertDialog.Description>{$t('voice.clearBody', { count: models.languages.length, size: total })}</AlertDialog.Description>
              </AlertDialog.Header>
              <AlertDialog.Footer>
                <AlertDialog.Cancel>{$t('common.cancel')}</AlertDialog.Cancel>
                <AlertDialog.Action variant="destructive" onclick={() => { confirming = false; void remove() }}>{$t('voice.clearAll')}</AlertDialog.Action>
              </AlertDialog.Footer>
            </AlertDialog.Content>
          </AlertDialog.Root>
        {/if}
      </div>
      <Item.Group class="gap-0! rounded-item border">
        <Item.Root size="sm">
          <Item.Content><Item.Title>{$t('voice.engine')}</Item.Title></Item.Content>
          <span class="tabular-nums text-muted-foreground" class:mr-9={models.baseReady}>{megabytes(engineBytes)}</span>
          {#if !models.baseReady}
            <Button size="sm" variant="outline" aria-label={$t('voice.downloadTarget', { target: $t('voice.engine') })} disabled={blocked} onclick={() => install()}>{$t('voice.download')}</Button>
          {/if}
        </Item.Root>
        {#if selected}
          <Item.Separator class="my-0" />
          <Item.Root size="sm" class="flex-nowrap">
            <ResponsiveSelect value={selected.key} onValueChange={key => { selectedKey = key; downloadFailed = false }}
              label={$t('voice.choosePack')} triggerClass="min-w-0 flex-1" contentClass="max-w-[90vw]"
              options={available} keyOf={pack => pack.key} labelOf={pack => packName(pack.languages)} disabled={blocked}>
              {#snippet trigger()}<span class="truncate">{packName(selected.languages)}</span>{/snippet}
              {#snippet option(pack)}<span class="break-words whitespace-normal">{packName(pack.languages)}</span>{/snippet}
            </ResponsiveSelect>
            <span class="tabular-nums text-muted-foreground">{megabytes(selected.bytes)}</span>
            <Button size="sm" aria-label={$t('voice.downloadTarget', { target: packName(selected.languages) })} disabled={blocked} onclick={() => install(selected)}>{$t('voice.download')}</Button>
          </Item.Root>
        {/if}
        {#if controller || downloadFailed}
          <Item.Root size="sm">
            <Item.Content>
              <Item.Title>{target ? packName(target.languages) : $t('voice.engine')}</Item.Title>
              {#if downloadFailed}
                <p role="alert" class="text-destructive">{$t('voice.downloadFailed')}</p>
              {:else if progress.total}
                <span class="tabular-nums text-muted-foreground">{megabytes(progress.loaded)} / {megabytes(progress.total)}</span>
                <Progress aria-label={$t('voice.download')} value={progress.loaded} max={progress.total} />
              {/if}
            </Item.Content>
            {#if downloadFailed}
              <Button variant="outline" size="sm" disabled={blocked} onclick={() => install(target)}>{$t('common.retry')}</Button>
            {:else}
              <Button variant="outline" size="sm" onclick={() => controller?.abort()}>{$t('common.cancel')}</Button>
            {/if}
          </Item.Root>
        {/if}
        {#each models.languages as pack (pack.key)}
          <Item.Separator class="my-0" />
          {@const language = packName(pack.languages)}
          <Item.Root size="sm">
            <Item.Content><Item.Title>{language}</Item.Title></Item.Content>
            <Item.Actions>
              <span class="tabular-nums text-muted-foreground">{megabytes(pack.bytes)}</span>
              <Button variant="ghost" size="icon-sm" disabled={busy || !!controller || inUse(pack.key)} aria-label={$t('voice.deletePack', { language })} onclick={() => remove(pack)}><TrashIcon /></Button>
            </Item.Actions>
          </Item.Root>
        {/each}
        {#if download?.packBytes && !models.languages.some(pack => pack.key === packFor(download.language)?.key)}
          <Item.Separator class="my-0" />
          {@const pack = packFor(download.language)}
          <Item.Root size="sm">
            <Item.Content>
              <Item.Title>{pack && packName(pack.languages)} · {$t('voice.packDownloading', { percent: $number(download.packLoaded/download.packBytes, {style:'percent'}) })}</Item.Title>
              <Progress aria-label={$t('voice.packs')} value={download.packLoaded} max={download.packBytes} />
            </Item.Content>
            <span class="tabular-nums text-muted-foreground">{megabytes(download.packLoaded)} / {megabytes(download.packBytes)}</span>
          </Item.Root>
        {/if}
      </Item.Group>
    {/if}
  </section>
{/if}
