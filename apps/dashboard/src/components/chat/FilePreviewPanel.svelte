<script lang="ts">
  import { beforeNavigate } from '$app/navigation'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { Textarea } from '$lib/components/ui/textarea/index.js'
  import type { PanelFile } from './panelFile.svelte'
  import MediaPreview from "./MediaPreview.svelte"
  import PdfFilePreview from './PdfFilePreview.svelte'
  import DirectoryPreview from "./DirectoryPreview.svelte"
  import HtmlFilePreview from './HtmlFilePreview.svelte'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Tabs from '$lib/components/ui/tabs/index.js'
  import * as Alert from '$lib/components/ui/alert/index.js'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import { Skeleton } from '$lib/components/ui/skeleton/index.js'
  import DelimitedTablePreview from './DelimitedTablePreview.svelte'
  import MarkdownFilePreview from './MarkdownFilePreview.svelte'
  import StructuredFilePreview from './StructuredFilePreview.svelte'
  import DeviceProvider from '../../device/DeviceProvider.svelte'
  import { type FilePreviewTarget } from './filePreviewContext'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import ArrowCounterClockwiseIcon from 'phosphor-svelte/lib/ArrowCounterClockwiseIcon'
  import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import BinaryIcon from 'phosphor-svelte/lib/BinaryIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import CodeIcon from 'phosphor-svelte/lib/CodeIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import DownloadSimpleIcon from 'phosphor-svelte/lib/DownloadSimpleIcon'
  import EyeIcon from 'phosphor-svelte/lib/EyeIcon'
  import FileArrowDownIcon from 'phosphor-svelte/lib/FileArrowDownIcon'
  import FileDashedIcon from 'phosphor-svelte/lib/FileDashedIcon'
  import FileXIcon from 'phosphor-svelte/lib/FileXIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'

import {createFilePreview} from '../../features/chat/filePreview.svelte'
import {untrack} from 'svelte'
  const failureStates = {
    missing: { icon: FileXIcon, title: 'files.missing', description: 'files.previewMissingDescription' },
    tooLarge: { icon: FileArrowDownIcon, title: 'files.previewTooLargeTitle', description: 'files.previewTooLarge' },
    officeFailed: { icon: WarningCircleIcon, title: 'files.previewFailedTitle', description: 'files.officeFailed' },
    officeTooLarge: { icon: FileArrowDownIcon, title: 'files.previewTooLargeTitle', description: 'files.officeTooLarge' },
    notText: { icon: BinaryIcon, title: 'files.previewNotTextTitle', description: 'files.previewNotText' },
    failed: { icon: WarningCircleIcon, title: 'files.previewFailedTitle', description: null },
  } as const
  const skeletonLines = [42, 68, 55, 0, 74, 61, 83, 36, 0, 58, 70, 47, 64, 29]

  let { target, owner, onclose, openFile, onselect }: {
    owner?: PanelFile
    target: FilePreviewTarget
    onclose: () => void
    openFile?: (next: FilePreviewTarget) => void
    onselect?: (next: FilePreviewTarget) => void
  } = $props()
  const preview = untrack(() => createFilePreview(target, openFile, onselect))
  const stack = useMobileStack()
  $effect(() => {
    if (!preview.dirty) return
    const host = owner ?? untrack(() => stack?.layers.at(-1))
    if (!host) return
    host.beforeClose = preview.discard
    return () => { host.beforeClose = undefined }
  })

  beforeNavigate(event => {
    if (!preview.dirty) return
    if (event.willUnload || !preview.discard()) event.cancel()
  })

  function saveShortcut(event: KeyboardEvent) {
    if (preview.editing && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
      event.preventDefault()
      void preview.save()
    }
  }
</script>

<svelte:window onkeydown={saveShortcut} />

{#snippet editActions()}
  <Button variant="ghost" size="icon-circle-sm" class={openFile ? "min-h-11 w-auto gap-2 px-4" : "p-0"} disabled={preview.saving} onclick={preview.discard} aria-label={$t('common.cancel')} title={$t('common.cancel')}>
    <ArrowCounterClockwiseIcon class="size-4" />{#if openFile}{$t('common.cancel')}{/if}
  </Button>
  <Button size="icon-circle-sm" class={openFile ? "min-h-11 w-auto gap-2 px-4" : "p-0"} disabled={!preview.dirty || preview.saving} onclick={preview.save} aria-label={$t('common.save')} title={$t('common.save')}>
    {#if preview.saving}<CircleNotchIcon class="size-4 animate-spin" />{:else}<CheckIcon class="size-4" />{/if}
    {#if openFile}{$t('common.save')}{/if}
  </Button>
{/snippet}
{#snippet actions()}
      {#if !preview.office && !preview.pdf && !preview.media}
      <Button variant="ghost" size="icon-circle-sm" class={openFile ? "min-h-11 w-auto gap-2 px-4" : "p-0"} disabled={preview.text === null} onclick={preview.copy} aria-label={$t('common.copy')} title={preview.copied ? $t('common.copied') : $t('common.copy')}>
        {#if preview.copied}<CheckIcon class="size-4 text-primary" />{:else}<CopyIcon class="size-4" />{/if}
      {#if openFile}{$t('common.copy')}{/if}</Button>
      {/if}
      <Button variant="ghost" size="icon-circle-sm" class={openFile ? "min-h-11 w-auto gap-2 px-4" : "p-0"} disabled={preview.receiving} onclick={preview.download} aria-label={$t('files.downloadNamed', {name: preview.name})} title={preview.receiving ? $t('files.receiving') : $t('files.download')}>
        {#if preview.receiving}<CircleNotchIcon class="size-4 animate-spin" />{:else}<DownloadSimpleIcon class="size-4" />{/if}{#if openFile}{$t('files.download')}{/if}
      </Button>
{/snippet}
<div bind:this={preview.panel} aria-label={$t('files.preview')} data-file-preview class="flex min-h-0 min-w-0 flex-1 flex-col">
  <Tabs.Root bind:value={preview.view} activationMode="manual" disabled={preview.saving} class="min-h-0 flex-1 gap-0">
    <header class="flex shrink-0 items-center gap-1 border-b px-2 py-2">
      {#if preview.canGoBack}
        <Button variant="ghost" size="icon-circle-sm" class="p-0" onclick={preview.back} aria-label={$t('files.previewBack')} title={$t('files.previewBack')}><ArrowLeftIcon class="size-4" /></Button>
      {/if}
      <div class="min-w-0 flex-1">
        <h2 class="truncate text-sm font-medium" title={preview.name}>{preview.name}</h2>
        <p class="truncate font-mono text-xs text-muted-foreground" title={preview.path}>{preview.path}</p>
      </div>
      {#if preview.text !== null && (preview.hasPreview || preview.editable)}
        {@const trigger = openFile ? "size-10 flex-none rounded-full p-0" : "size-6 flex-none rounded-full p-0"}
        <Tabs.List aria-label={$t('files.previewMode')} class="shrink-0 rounded-full">
          {#if preview.hasPreview}
            <Tabs.Trigger value="preview" class={trigger} aria-label={$t('files.preview')} title={$t('files.preview')}><EyeIcon class="size-4" /></Tabs.Trigger>
          {/if}
          <Tabs.Trigger value="source" class={trigger} aria-label={$t('files.source')} title={$t('files.source')}><CodeIcon class="size-4" /></Tabs.Trigger>
          {#if preview.editable}
            <Tabs.Trigger value="edit" class={trigger} aria-label={$t('common.edit')} title={$t('common.edit')}>
              <PencilSimpleIcon class="size-4" />
              {#if preview.dirty}
                <span class="absolute top-0 right-0 size-2 rounded-full bg-destructive" title={$t('files.unsaved')}><span class="sr-only">{$t('files.unsaved')}</span></span>
              {/if}
            </Tabs.Trigger>
          {/if}
        </Tabs.List>
      {/if}
      {#if preview.editing}
        {#if !openFile}{@render editActions()}{/if}
      {:else}
        {#if !preview.media}<Button variant="ghost" size="icon-circle-sm" class="p-0" disabled={preview.text === null && !preview.failure && !preview.directory && !preview.office && !preview.pdf} onclick={preview.refresh} aria-label={$t('common.refresh')} title={$t('common.refresh')}><ArrowClockwiseIcon class="size-4" /></Button>{/if}
        {#if !openFile && preview.showActions}{@render actions()}{/if}
      {/if}
      {#if !openFile}
        <Button variant="ghost" size="icon-circle-sm" class="p-0" disabled={preview.saving} onclick={() => { if (preview.discard()) onclose() }} aria-label={$t('files.closeFile')} title={$t('files.closeFile')}><XIcon class="size-4" /></Button>
      {/if}
    </header>
    <span class="sr-only" role="status">{preview.copied ? $t('common.copied') : preview.receiving ? $t('files.receiving') : ''}</span>
    {#if preview.task?.error}
      <Alert.Root variant="destructive" class="mx-4 mt-3 w-auto">
        <WarningCircleIcon />
        <Alert.Description class="break-words">{preview.task.error}</Alert.Description>
      </Alert.Root>
    {/if}
    {#if preview.editing}
      <Tabs.Content value="edit" class="flex min-h-0 flex-col">
        {#if preview.saveError}
          <Alert.Root variant="destructive" class="mx-3 mt-3 w-auto">
            <WarningCircleIcon />
            <Alert.Description>
              {$t(preview.saveError)}
              {#if preview.saveError === 'files.conflict'}
                <Button variant="outline" size="sm" onclick={preview.refresh}>{$t('common.refresh')}</Button>
              {/if}
            </Alert.Description>
          </Alert.Root>
        {/if}
        <Textarea bind:value={preview.draft} readonly={preview.saving} aria-label={preview.name}
          spellcheck={false} autocapitalize="off"
          class="min-h-0 flex-1 resize-none field-sizing-fixed rounded-none border-0 p-4 font-mono leading-relaxed focus-visible:ring-0 md:text-sm"
          {@attach node => { node.focus() }} />
      </Tabs.Content>
    {:else if preview.failure}
      {@const state = failureStates[preview.failure.kind]}
      <Empty.Root role="alert" class="min-h-0 p-8">
        <Empty.Header>
          <Empty.Media class={['size-12 rounded-item', preview.failure.kind === 'missing' || preview.failure.kind === 'failed' ? 'bg-destructive/10 text-destructive' : 'bg-muted text-muted-foreground']}>
            <state.icon class="size-6" />
          </Empty.Media>
          <Empty.Title>{$t(state.title)}</Empty.Title>
          <Empty.Description class="break-words">{state.description ? $t(state.description) : preview.failure.kind === 'failed' && preview.failure.message}</Empty.Description>
        </Empty.Header>
        <Empty.Content>
          {#if preview.failure.kind === 'tooLarge' || preview.failure.kind === 'notText' || preview.failure.kind === 'officeTooLarge' || preview.failure.kind === 'officeFailed'}
            <Button size="sm" disabled={preview.receiving} onclick={preview.download}><DownloadSimpleIcon data-icon="inline-start" />{$t('files.download')}</Button>
          {:else}
            <Button variant="outline" size="sm" onclick={preview.refresh}><ArrowClockwiseIcon data-icon="inline-start" />{$t('common.retry')}</Button>
          {/if}
        </Empty.Content>
      </Empty.Root>
    {:else if preview.directory}
      <DeviceProvider device={target.device}>
        <DirectoryPreview sessionId={target.sessionId} listing={preview.directory} breadcrumbs={preview.breadcrumbs} goBack={preview.goBack} />
      </DeviceProvider>
    {:else if preview.pdf}
      <PdfFilePreview openLabel={$t('preview.newTab')} blob={preview.pdf} title={$t('files.previewNamed', {name: preview.name})} />
    {:else if preview.office}
      {@const View = preview.office.View}
      <View document={preview.office.document} />
    {:else if preview.media}
      {#key preview.path}
        <MediaPreview name={preview.name} read={signal => target.device.fileApi.pathFileContent(target.sessionId, preview.path, signal)} download={preview.download} receiving={preview.receiving} />
      {/key}
    {:else if preview.text === null}
      <div role="status" aria-label={$t('files.loadingPreview')} class="min-h-0 flex-1 space-y-2.5 overflow-hidden p-4">
        {#each skeletonLines as width, index (index)}
          <Skeleton class="h-3 rounded-tooltip" style="width: {width}%" />
        {/each}
      </div>
    {:else if preview.text === '' && !preview.treeFormat}
      <Empty.Root class="min-h-0 p-8">
        <Empty.Header>
          <Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><FileDashedIcon class="size-6" /></Empty.Media>
          <Empty.Title>{$t('files.emptyFile')}</Empty.Title>
        </Empty.Header>
      </Empty.Root>
    {:else}
      {#if preview.hasPreview}
        <Tabs.Content value="preview" class={['min-h-0 flex-1', preview.framePreview ? 'overflow-hidden' : preview.delimiter ? 'overflow-auto overscroll-contain' : 'overflow-auto overscroll-contain p-4']} data-file-preview-content>
          {#if preview.framePreview}
            {#if preview.view === 'preview'}
              {#key [preview.path, preview.text]}
                <HtmlFilePreview device={target.device} sessionId={target.sessionId} basePath={preview.path} title={$t('files.previewNamed', {name: preview.name})} text={preview.text} />
              {/key}
            {/if}
          {:else if preview.delimiter}
            <DelimitedTablePreview text={preview.text} delimiter={preview.delimiter} />
          {:else if preview.treeFormat}
            <StructuredFilePreview source={preview.text} format={preview.treeFormat} />
          {:else}
            {#key target.device}
              <DeviceProvider device={target.device}>
                <MarkdownFilePreview content={preview.text} sessionId={target.sessionId} linkBase={preview.path} />
              </DeviceProvider>
            {/key}
          {/if}
        </Tabs.Content>
      {/if}
      <Tabs.Content value="source" class="min-h-0 flex-1 overflow-auto overscroll-contain p-4" data-file-preview-content>
        <div class="file-source font-mono text-xs leading-relaxed">{@html preview.highlighted}</div>
      </Tabs.Content>
    {/if}
  </Tabs.Root>
  {#if openFile && preview.showActions}
    <footer class="flex shrink-0 justify-around border-t p-2">
      {#if preview.editing}{@render editActions()}{:else}{@render actions()}{/if}
    </footer>
  {/if}
</div>

<style>
  .file-source :global(pre.shiki) {
    min-width: 100%;
    width: max-content;
    margin: 0;
    background: transparent !important;
  }
</style>
