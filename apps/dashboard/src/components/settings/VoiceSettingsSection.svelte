<script lang="ts">
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { baseAssets, packs } from '$lib/voice/models'
  import { toast } from 'svelte-sonner'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import MicrophoneIcon from 'phosphor-svelte/lib/MicrophoneIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import ShortcutRecorder from './ShortcutRecorder.svelte'
  import { IsMobile } from '$lib/hooks/is-mobile.svelte'
  import { Badge } from '$lib/components/ui/badge'
  import { currentLocale, t } from '$lib/i18n'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import * as Item from '$lib/components/ui/item'
  import { Progress } from '$lib/components/ui/progress'
  import { clearVoiceModels, deleteVoicePack, initialLanguage, listVoiceModels, packFor, supportsVoiceInput } from '$lib/voice'
  import { createVoiceDownload, inUse, megabytes, packName, voiceActivity } from '$lib/voice/models.svelte'

  const mobile = new IsMobile()
  const supported = supportsVoiceInput()
  let models = $state.raw<Awaited<ReturnType<typeof listVoiceModels>>>()
  let busy = $state(false)
  let confirming = $state(false)
  let failed = $state(false)
  const download = createVoiceDownload()
  const engineBytes = baseAssets.reduce((sum, file) => sum + file.bytes, 0)
  let selectedKey = $state(supported ? packFor(initialLanguage(navigator.language))?.key : undefined)
  const browserPacks = new Set(navigator.languages.map(locale => packFor(locale.split('-')[0])?.key))
  const names = $derived(new Intl.DisplayNames([$currentLocale], { type: 'language' }))
  const localized = (languages: string[]) => languages.map(code => names.of(code) ?? code).join(' · ')
  const available = $derived(packs
    .filter(pack => !models?.languages.some(item => item.key === pack.key))
    .map(pack => ({
      pack, name: localized(pack.languages), native: packName(pack.languages), matches: browserPacks.has(pack.key),
    }))
    .sort((a, b) => Number(b.matches) - Number(a.matches) || a.name.localeCompare(b.name, $currentLocale)))
  const selected = $derived(available.find(item => item.pack.key === selectedKey) ?? available[0])
  const missingBytes = $derived(engineBytes - (models?.baseBytes ?? 0))
  const percent = $derived(download.progress.total ? Math.round(download.progress.loaded * 100 / download.progress.total) : 0)
  const blocked = $derived(busy || !!voiceActivity.language || download.active)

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
    if (download.active || busy || (pack ? inUse(pack.key) : voiceActivity.language)) return
    download.reset()
    busy = true
    try {
      if (pack) {
        if (await deleteVoicePack(pack.key)) {
          toast.success($t('voice.packDeleted', { language: localized(pack.languages), size: megabytes(pack.bytes) }))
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
  <section class="space-y-2 text-sm" aria-labelledby="voice-title">
    <h2 id="voice-title" class="font-semibold text-heading">{$t('voice.start')}</h2>
    {#if !mobile.current}
      <ShortcutRecorder>
        {#snippet children(controls, feedback)}
          <Item.Root class="px-0" size="sm">
            <Item.Content>
              <Item.Title>{$t('voice.shortcut')}</Item.Title>
              <Item.Description class="line-clamp-none">{$t('voice.shortcutHint')}</Item.Description>
            </Item.Content>
            {@render controls('toggleVoiceInput')}
          </Item.Root>
          {@render feedback('toggleVoiceInput')}
        {/snippet}
      </ShortcutRecorder>
    {/if}
    {#if failed}
      <p role="alert">{$t('voice.cacheError')}</p>
      <Button variant="outline" size="sm" onclick={() => voiceActivity.revision++}>{$t('common.retry')}</Button>
    {:else if models}
      {@const total = megabytes(models.totalBytes)}
      {#if models.languages.length}
        <Item.Root class="px-0" size="sm">
          <Item.Content>
            <Item.Title>{$t('voice.languages')}</Item.Title>
            <Item.Description class="line-clamp-none">{$t('voice.languagesHint')}</Item.Description>
          </Item.Content>
          <Item.Actions>{@render picker(true)}</Item.Actions>
        </Item.Root>
        <Item.Group class="gap-0! divide-y! overflow-hidden rounded-item border">
          {#each models.languages as pack (pack.key)}
            {@const language = localized(pack.languages)}
            <Item.Root role="listitem" size="sm" class="min-h-14 flex-nowrap rounded-none border-0 border-border">
              <Item.Content class="min-w-0 gap-0.5">
                {@render languageName(language, packName(pack.languages))}
              </Item.Content>
              <Item.Actions>
                {#if inUse(pack.key)}<Badge variant="secondary">{$t('voice.inUse')}</Badge>{/if}
                <span class="tabular-nums text-muted-foreground">{megabytes(pack.bytes)}</span>
                <Button variant="ghost" size="icon-sm" class="text-muted-foreground hover:text-destructive"
                  disabled={busy || download.active || inUse(pack.key)} aria-label={$t('voice.deletePack', { language })} onclick={() => remove(pack)}><TrashIcon /></Button>
              </Item.Actions>
            </Item.Root>
          {/each}
          {#if download.active || download.failed}
            <Item.Root role="listitem" class="relative flex-nowrap rounded-none border-0 border-border">
              <Item.Content class="min-w-0">
                <Item.Title>{download.target ? localized(download.target.languages) : $t('voice.engine')}</Item.Title>
                {@render status()}
              </Item.Content>
              {#if download.failed}
                <Button variant="outline" size="sm" disabled={blocked} onclick={() => download.install(download.target)}>{$t('common.retry')}</Button>
                <Button variant="ghost" size="icon-sm" aria-label={$t('common.close')} onclick={download.reset}><XIcon /></Button>
              {:else}
                {@render progress()}
              {/if}
            </Item.Root>
          {/if}
        </Item.Group>
      {:else if selected}
        <Item.Root variant="outline" class="relative overflow-hidden p-4">
          <Item.Media class="rounded-item bg-muted p-2"><MicrophoneIcon class="size-5" /></Item.Media>
          <Item.Content>
            <Item.Title>{download.active ? selected.name : $t('voice.setupTitle')}</Item.Title>
            {#if download.active || download.failed}
              {@render status()}
            {:else}
              <Item.Description class="line-clamp-none">{$t('voice.setupHint')}</Item.Description>
            {/if}
          </Item.Content>
          {#if download.active}
            {@render progress()}
          {:else}
            <Item.Actions class="w-full md:w-auto">
              {@render picker(false)}
              <Button disabled={blocked} onclick={() => download.install(selected.pack)}>
                {download.failed ? $t('common.retry') : $t('voice.download')} · {megabytes(selected.pack.bytes + missingBytes)}
              </Button>
            </Item.Actions>
          {/if}
        </Item.Root>
      {/if}
      {#if models.totalBytes}
        <div class="flex items-center justify-between gap-2 text-xs text-muted-foreground tabular-nums">
          {#if !models.baseReady && models.languages.length}
            <div class="flex flex-wrap items-center gap-2">
              {$t('voice.missingEngine', { size: total })}
              {#if download.target || !(download.active || download.failed)}
                <Button size="sm" variant="outline" disabled={blocked} onclick={() => download.install()}>{$t('voice.download')} · {megabytes(missingBytes)}</Button>
              {/if}
            </div>
          {:else}
            <span>{$t('voice.storage', { size: total, engine: megabytes(models.baseBytes) })}</span>
          {/if}
          <AlertDialog.Root bind:open={confirming}>
            <AlertDialog.Trigger class={buttonVariants({ variant: 'ghost', size: 'sm', class: 'text-muted-foreground hover:text-destructive' })} disabled={blocked}>{$t('voice.clearAll')}</AlertDialog.Trigger>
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
        </div>
      {/if}
    {/if}
  </section>
{/if}

{#snippet languageName(name: string, native: string)}
  <span class="font-medium">{name}</span>
  {#if name !== native}<span class="text-xs text-muted-foreground">{native}</span>{/if}
{/snippet}

{#snippet picker(add: boolean)}
  {@const label = $t(add ? 'voice.addLanguage' : 'voice.choosePack')}
  <ResponsiveSelect searchable {label} disabled={blocked || !available.length}
    value={add ? undefined : selected?.pack.key}
    onAction={add ? item => download.install(item.pack) : undefined}
    onValueChange={key => { selectedKey = key; download.reset() }}
    align={add ? 'end' : 'start'} options={available} keyOf={item => item.pack.key}
    labelOf={item => [item.name, item.native, ...item.pack.languages].join(' ')}
    groupOf={item => item.matches ? $t('voice.browserMatches') : available[0]?.matches ? $t('voice.otherLanguages') : ''}
    triggerClass={add ? buttonVariants({ variant: 'outline', size: 'sm' }) : 'min-w-0 flex-1 md:w-40'}
    contentClass="w-88 max-h-[min(24rem,var(--bits-popover-content-available-height))]" itemClass="py-2 md:text-sm">
    {#snippet trigger()}
      {#if add}<PlusIcon />{label}{:else}<span class="truncate">{selected?.name}</span>{/if}
    {/snippet}
    {#snippet option(item)}
      <span class="flex flex-1 flex-col">{@render languageName(item.name, item.native)}</span>
      <span class="text-xs text-muted-foreground tabular-nums">{megabytes(item.pack.bytes)}</span>
    {/snippet}
  </ResponsiveSelect>
{/snippet}

{#snippet status()}
  {#if download.failed}
    <p role="alert" class="text-xs text-destructive">{$t('voice.downloadFailed')}</p>
  {:else}
    <span class="text-xs tabular-nums text-muted-foreground">{$t('voice.downloadingLabel')} · {megabytes(download.progress.loaded)} / {megabytes(download.progress.total)}</span>
  {/if}
{/snippet}

{#snippet progress()}
  <span class="tabular-nums">{percent}%</span>
  <Button variant="outline" size="sm" onclick={download.cancel}>{$t('common.cancel')}</Button>
  <Progress class="absolute inset-x-0 bottom-0 rounded-none" aria-label={$t('voice.download')} value={percent} />
{/snippet}
