<script lang="ts">
  import { toast } from 'svelte-sonner'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import { t, number } from '$lib/i18n'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import * as Item from '$lib/components/ui/item'
  import { Progress } from '$lib/components/ui/progress'
  import { clearVoiceModels, deleteVoicePack, initialLanguage, listVoiceModels, packFor, supportsVoiceInput } from '$lib/voice'
  import { inUse, languageName, megabytes, packName, voiceActivity } from '$lib/voice/models.svelte'

  const supported = supportsVoiceInput()
  let models = $state.raw<Awaited<ReturnType<typeof listVoiceModels>>>()
  let busy = $state(false)
  let confirming = $state(false)
  let failed = $state(false)
  const download = $derived(voiceActivity.download)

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
    if (busy || (pack ? inUse(pack.key) : voiceActivity.language || download)) return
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
        <Item.Description class="line-clamp-none">{$t('voice.settingsBody')}</Item.Description>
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
            <AlertDialog.Trigger class={buttonVariants({ variant: 'outline', size: 'sm' })} disabled={busy || !!voiceActivity.language || !!download}>{$t('voice.clearAll')}</AlertDialog.Trigger>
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
      {#if models.totalBytes || download}
        <Item.Group class="gap-0! rounded-item border">
          {#if models.baseBytes}
            <Item.Root size="sm">
              <Item.Content>
                <Item.Title>{$t('voice.engine')}</Item.Title>
                <Item.Description class="line-clamp-none">{$t('voice.engineBody')}</Item.Description>
              </Item.Content>
              <span class="mr-9 tabular-nums text-muted-foreground">{megabytes(models.baseBytes)}</span>
            </Item.Root>
          {/if}
          {#each models.languages as pack, index (pack.key)}
            {#if index || models.baseBytes}<Item.Separator class="my-0" />{/if}
            {@const language = packName(pack.languages)}
            <Item.Root size="sm">
              <Item.Content><Item.Title>{language}</Item.Title></Item.Content>
              <Item.Actions>
                <span class="tabular-nums text-muted-foreground">{megabytes(pack.bytes)}</span>
                <Button variant="ghost" size="icon-sm" disabled={busy || inUse(pack.key)} aria-label={$t('voice.deletePack', { language })} onclick={() => remove(pack)}><TrashIcon /></Button>
              </Item.Actions>
            </Item.Root>
          {/each}
          {#if download && !models.languages.some(pack => pack.key === packFor(download.language)?.key)}
            {#if models.totalBytes}<Item.Separator class="my-0" />{/if}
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
      {:else}
        <p class="text-muted-foreground">{$t('voice.noPacks', { language: languageName(initialLanguage(navigator.language)), size: '42 MB' })}</p>
      {/if}
    {/if}
  </section>
{/if}
