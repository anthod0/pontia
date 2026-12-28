<script lang="ts">
  import VoiceSetup from './VoiceSetup.svelte'
  import VoiceAction from './VoiceAction.svelte'
  import { createVoiceComposer } from '../../features/chat/voiceComposer.svelte'
  import type { ChatMention } from '$lib/chatMention'
  import { createComposer } from "../../features/chat/composer.svelte"
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { t, translate } from '$lib/i18n';
  import { tick, type Snippet } from 'svelte'
  import ArrowsOutIcon from 'phosphor-svelte/lib/ArrowsOutIcon'
  import ArrowsInIcon from 'phosphor-svelte/lib/ArrowsInIcon'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import StackSimpleIcon from 'phosphor-svelte/lib/StackSimpleIcon'
  import StopIcon from 'phosphor-svelte/lib/StopIcon'
  import NotePencilIcon from 'phosphor-svelte/lib/NotePencilIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import SignOutIcon from 'phosphor-svelte/lib/SignOutIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import PushPinSlashIcon from 'phosphor-svelte/lib/PushPinSlashIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import BroomIcon from 'phosphor-svelte/lib/BroomIcon'
  import BoxArrowUpIcon from 'phosphor-svelte/lib/BoxArrowUpIcon'
  import GaugeIcon from 'phosphor-svelte/lib/GaugeIcon'
  import ListPlusIcon from 'phosphor-svelte/lib/ListPlusIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import ComposerAddMenu from './ComposerAddMenu.svelte'
  import SecretInputDialog from './SecretInputDialog.svelte'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js'
  import * as PromptInput from '$lib/components/ai-elements/prompt-input/index.js'
  import UploadAttachments from './UploadAttachments.svelte'
  import { useFileDrop, type FileDropTarget } from './fileDrop.svelte'
  import { observePromptWrap } from '$lib/components/file-picker/promptLine'
  import TopicComposerCaption from './TopicComposerCaption.svelte'
  import ChatCommandInput from './ChatCommandInput.svelte'
  import { type ChatCommand } from '$lib/chatCommands'
  import { Button } from '$lib/components/ui/button/index.js'
  import { cn } from '$lib/utils.js'
  import * as Dialog from '$lib/components/ui/dialog/index.js'
  import { promptValueAfterEnter } from '$lib/promptEnterBehavior'
  import type { BotTopicRef, FilePickerFileView, MessageMode } from '../../api/types'
  import WorkflowReferenceChips from '../../features/workflows/WorkflowReferenceChips.svelte'


  interface Props {
    value: string
    disabled?: boolean
    submitDisabled?: boolean
    placeholder?: string | string[]
    busy?: boolean
    workspaceId?: string | null
    topicsLoading?: boolean
    onCreateTopic?: (title: string) => Promise<string>
    mentions?: ChatMention[]
    topics?: BotTopicRef[]
    onSelectTopic?: (id?: string) => void
    topicTitle?: string
    inputId?: string
    fullscreen?: boolean
    submitLabel?: string
    startSession?: boolean
    submitIntent?: 'send' | 'steer' | 'queue'
    busyKind?: 'sending' | 'resuming' | 'starting'
    submitDisabledHint?: string
    interruptMode?: boolean
    interruptBusy?: boolean
    autofocus?: boolean
    commands?: ChatCommand[]
    tray?: Snippet
    header?: Snippet
    prefix?: Snippet
    onRemovePrefix?: () => void
    onWorkflowOpen?: (workflowId: string) => void
    draftId?: string
    retainDraft?: boolean
    onSubmit: (message: string, mode: MessageMode) => void | Promise<boolean | void>
    onInterrupt?: () => void
    onFocus?: () => void
  }

  let {
    value = $bindable(''),
    disabled = false,
    submitDisabled = false,
    placeholder = $t('chat.followUp'),
    busy = false,
    workspaceId = null,
    mentions,
    topics,
    topicsLoading = false,
    onCreateTopic,
    onSelectTopic,
    topicTitle,
    inputId,
    fullscreen = false,
    submitLabel = $t('common.send'),
    startSession = false,
    submitIntent = 'send',
    busyKind = startSession ? 'starting' : 'sending',
    submitDisabledHint,
    interruptMode = false,
    interruptBusy = false,
    autofocus = false,
    commands = [],
    tray,
    header,
    prefix,
    onRemovePrefix,
    onWorkflowOpen,
    draftId,
    retainDraft = false,
    onSubmit,
    onInterrupt,
    onFocus,
  }: Props = $props()

  const captionId = $props.id()
  let fullscreenOpen = $state(false)
  const controller = createComposer({
    get topicsLoading() { return topicsLoading },
    get onCreateTopic() { return onCreateTopic },
    get onSelectTopic() { return onSelectTopic },
    get value() { return value },
    set value(next) { value = next },
    get draftId() { return draftId },
    get retainDraft() { return retainDraft },
    get disabled() { return disabled },
    get busy() { return busy },
    get submitDisabled() { return submitDisabled },
    get commands() { return commands },
    get onSubmit() { return onSubmit },
    closeExpanded: () => { fullscreenOpen = false },
  })
  const command = $derived(controller.command)
  const commandArgumentMissing = $derived(command?.name === '/rename' && value.trim() === '/rename')
  const hasPrefix = $derived(Boolean(prefix) || controller.workflowReferences.length > 0)
  let inlineInput = $state<HTMLDivElement | null>(null)
  // Sticky until the draft is cleared, so a line that only wraps in the narrow compact row cannot flip layouts back and forth.
  let multiline = $state(false)
  const compact = $derived(fullscreen && !multiline)
  let uploadPicker = $state<{ choose: () => void } | null>(null)
  let fullscreenUploadPicker = $state<{ choose: () => void } | null>(null)
  function commandActionFor(item: ChatCommand): { label: string; icon: typeof NotePencilIcon } {
    if (item.name.startsWith('/reasoning ')) return { label: $t('effort.change'), icon: GaugeIcon }
    switch (item.name) {
      case '/new': return { label: $t('chat.new'), icon: NotePencilIcon }
      case '/rename': return { label: $t('common.rename'), icon: PencilSimpleIcon }
      case '/exit': return { label: $t('common.exit'), icon: SignOutIcon }
      case '/reload': return { label: $t('bots.reload'), icon: ArrowClockwiseIcon }
      case '/compact': return { label: $t('compaction.action'), icon: StackSimpleIcon }
      case '/pin': return item.active ? { label: $t('sessions.unpin'), icon: PushPinSlashIcon } : { label: $t('sessions.pin'), icon: PushPinIcon }
      case '/archive': return item.active ? { label: $t('common.unarchive'), icon: BoxArrowUpIcon } : { label: $t('common.archive'), icon: ArchiveIcon }
    }
    throw new Error(`Unknown chat command action: ${item.name}`)
  }
  const mentionIdentities = new Map<string, FilePickerFileView>()
  let fullscreenEditor = $state<ChatCommandInput | null>(null)
  let editor = $state<ChatCommandInput | null>(null)
  let focusCommandInput = false
  const availableCommands = $derived(startSession ? [] : commands.filter((item) => !item.disabledReason))
  // Fixed menu groups.
  const menuGroups: { names: ChatCommand['name'][] }[] = [
    { names: ['/new'] },
    { names: ['/rename', '/pin', '/archive'] },
    { names: ['/compact'] },
    { names: ['/exit'] },
  ]
  const visibleMenuGroups = $derived(menuGroups
    .map(group => ({
      commands: group.names.flatMap(name => availableCommands.filter(item => item.name === name)),
    }))
    .filter(group => group.commands.length > 0))
  const commandAction = $derived(command ? commandActionFor(command) : undefined)
  const commandBusy = $derived(disabled && Boolean(command))
  const submitBusy = $derived(controller.sending || busy || commandBusy || (controller.uploadInProgress && !command))
  const submitLabelText = $derived.by(() => {
    if (controller.sentAwaitingCleanup) return $t('files.clearSent')
    if (commandAction) return commandAction.label
    if (controller.uploadInProgress) return $t('files.uploadingShort')
    if ((controller.sending || busy) && busyKind === 'resuming') return $t('chat.resuming')
    if ((controller.sending || busy) && busyKind === 'starting') return $t('chat.startingShort')
    if (controller.sending) return $t('chat.sendingShort')
    if (busy) {
      return $t('chat.sendingShort')
    }
    if (submitIntent === 'steer') return $t('chat.steer')
    if (submitIntent === 'queue') return $t('chat.queue')
    return submitLabel
  })
  const submitAriaLabel = $derived.by(() => {
    if (controller.sentAwaitingCleanup) return $t('files.dismissSent')
    if ((controller.sending || busy) && busyKind === 'resuming') return $t('chat.resuming')
    if ((controller.sending || busy) && busyKind === 'starting') return $t('chat.starting')
    if (controller.sending || (busy && busyKind === 'sending')) return $t('chat.sending')
    return submitLabelText
  })
  const submitIcon = $derived(
    controller.sentAwaitingCleanup
      ? BroomIcon
      : commandAction?.icon ?? (submitIntent === 'queue' ? ListPlusIcon : undefined),
  )
  const submitVariant = $derived(command?.name === '/exit' ? 'destructive' : 'default')
  const tooltipSide = $derived(controller.attachments.items.length > 0 || hasPrefix ? 'left' : 'top')
  const submitTooltip = $derived.by(() => {
    if (controller.sentAwaitingCleanup) return $t('files.dismissSentHint')
    if (controller.uploadFailed) return $t('files.retryOrRemove')
    if (commandArgumentMissing) return $t('chat.renameArgument')
    if (controller.cannotSubmit) return submitDisabledHint
    if (submitBusy) return undefined
    if (submitIntent === 'queue') return $t('shortcuts.queueMessage')
  })
  const submitShortcut = $derived(submitTooltip && !controller.cannotSubmit && !submitBusy ? 'Enter' : undefined)
  const secondaryTooltip = $derived(submitIntent === 'steer' && !controller.cannotSubmit && !submitBusy ? $t('chat.queue') : undefined)
  const secondaryShortcut = $derived(secondaryTooltip ? 'Tab' : undefined)
  $effect(() => {
    if (!value) multiline = false
  })

  $effect(() => {
    const wrapper = inlineInput
    if (compact && wrapper) return observePromptWrap(wrapper, () => (multiline = true))
  })

  const voiceDisabled = $derived(disabled || busy || controller.sending)
  const voice = createVoiceComposer({
    editor: () => (fullscreenOpen ? fullscreenEditor : editor)?.getEditor(),
    history: () => controller.history,
    disabled: () => voiceDisabled,
    empty: () => value === '',
    send(text) {
      value = text
      submitAndCloseFullscreen()
    },
  })
  const cancelStyle = $derived(voice.cancelling && 'border-destructive! ring-3 ring-destructive/15 [&_[role=textbox]]:line-through [&_[role=textbox]]:decoration-destructive')
  const primary = $derived(voice.action(!value.trim() && !controller.attachments.items.length && !controller.workflowReferences.length, interruptMode))

  export function focusInput(): void {
    (fullscreenOpen ? fullscreenEditor : editor)?.focusEnd()
  }

  async function openFullscreen(): Promise<void> {
    fullscreenOpen = true
    await tick()
    fullscreenEditor?.focusEnd()
  }

  export function submit(mode:MessageMode='immediate') {return !voice.pending && controller.submit(mode)}
  function chooseMenuCommand(selected: ChatCommand): void {
    if (voice.pending || disabled || busy || selected.disabledReason) return
    if (selected.name === '/rename') {
      value = '/rename '
      focusCommandInput = true
      return
    }
    controller.executeCommand(selected)
  }

  function restoreCommandFocus(event: Event): void {
    if (!focusCommandInput) return
    event.preventDefault()
    focusCommandInput = false
    void tick().then(() => (fullscreenOpen ? fullscreenEditor : editor)?.focusEnd())
  }

  function submitAndCloseFullscreen(): void {
    if (submit()) fullscreenOpen = false
  }

  function interrupt(closeFullscreen = false): void {
    if (interruptBusy || !onInterrupt) return
    if (closeFullscreen) fullscreenOpen = false
    onInterrupt()
  }

  // Office apps put a rendered image next to copied rich text; keep pasting that as text.
  function pasteFiles(event: ClipboardEvent): void {
    const data = event.clipboardData
    if (!controller.uploads || controller.uploadUnavailable || !data?.files.length || data.types.includes('text/rtf')) return
    event.preventDefault()
    event.stopPropagation()
    void controller.uploads.add(Array.from(data.files))
  }

  const fileDrop = useFileDrop()
  let composerForm = $state<HTMLFormElement | null>(null)
  const dropTarget: FileDropTarget = {
    get unavailableReason() {
      if (!controller.uploadUnavailable) return null
      if (!controller.attachments.ready) return translate('files.dropPreparing')
      if (busy || controller.sending) return translate('files.dropSending')
      return translate('files.dropDisabled')
    },
    get element() { return composerForm },
    add: files => void controller.uploads?.add(files),
  }
  $effect(() => {
    if (!fileDrop || !controller.uploads) return
    return fileDrop.register(dropTarget)
  })
  const dropHighlighted = $derived(fileDrop?.activeTarget === dropTarget)

  function handleKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return
    const queueInput = !event.shiftKey && !event.ctrlKey && !event.metaKey
      && ((event.key === 'Tab' && !event.altKey) || (event.key === 'Enter' && event.altKey))
    if (queueInput) {
      if (controller.cannotSubmit || command || (event.key === 'Tab' && value.trim() && commands.some(item => item.name.startsWith(value.trim())))) return
      event.preventDefault()
      submit('queue')
      return
    }
    const isPlainEnter = event.key === 'Enter' && !event.shiftKey && !event.ctrlKey && !event.metaKey
    if (!isPlainEnter) return

    const nextValue = promptValueAfterEnter(value)
    if (nextValue !== null) {
      event.preventDefault()
      value = nextValue
      return
    }

    event.preventDefault()
    submit()
  }

  function removePrefixItem(): void {
    if (!controller.removeLastWorkflowReference()) onRemovePrefix?.()
  }
</script>

{#if voice.setup}<VoiceSetup {voice}/>{/if}
{#if voice.supported}<span class="sr-only" role="status">{voice.status}</span>{/if}
{#if controller.detected}
  <SecretInputDialog open={true} suggestion={controller.detected} onConfirm={controller.finishReview} onDismiss={() => controller.finishReview()} onClose={focusInput} />
{/if}

{#snippet uploadButton(picker: { choose: () => void } | null)}
  {#if controller.uploads}
    <ComposerAddMenu {voice} disabled={voice.pending || !!controller.uploadUnavailable} onSelectFile={() => picker?.choose()} onUpload={file => void controller.uploads?.add([file])} onConfirm={secret => controller.uploads?.addSecret(secret)} onClose={focusInput}/>

  {/if}
{/snippet}

{#snippet primaryAction(closeFullscreen = false)}
  {#if primary === 'voice'}
    <VoiceAction {voice} pill={fullscreen} disabled={voiceDisabled}/>
  {:else if primary === 'interrupt'}
    <PromptInput.Submit
      type="button"
      pill={fullscreen}
      disabled={interruptBusy}
      busy={interruptBusy}
      label={interruptBusy ? $t('chat.stopping') : $t('chat.stop')}
      ariaLabel={$t('chat.interrupt')}
      tooltip={$t('chat.interrupt')}
      {tooltipSide}
      icon={StopIcon}
      iconWeight="fill"
      labelClass={compact && !closeFullscreen ? 'max-sm:sr-only' : undefined}
      onclick={() => interrupt(closeFullscreen)}
    />
  {:else}
    <PromptInput.Submit
      pill={fullscreen}
      disabled={controller.cannotSubmit}
      busy={submitBusy}
      label={submitLabelText}
      ariaLabel={submitAriaLabel}
      icon={submitIcon}
      variant={submitVariant}
      tooltip={submitTooltip}
      shortcut={submitShortcut}
      {secondaryTooltip}
      {secondaryShortcut}
      {tooltipSide}
      labelClass={compact && !closeFullscreen ? 'max-sm:sr-only' : undefined}
    />
  {/if}
{/snippet}

{#snippet actions()}
  {#if visibleMenuGroups.length > 0}
    <div class="shrink-0">
      <DropdownMenu.Root>
        <DropdownMenu.Trigger>
          {#snippet child({ props })}
            <Button {...props} type="button" variant="ghost" size="icon-sm" aria-label={$t('chat.actions')} title={$t('chat.actions')} disabled={voice.pending || disabled || busy}>
              <DotsThreeVerticalIcon class="size-5" />
            </Button>
          {/snippet}
        </DropdownMenu.Trigger>
        <DropdownMenu.Content aria-label={$t('chat.actions')} side="top" align="end" class="w-64" preventScroll={false} onCloseAutoFocus={restoreCommandFocus}>
          {#each visibleMenuGroups as group, index}
            {#if index > 0}<DropdownMenu.Separator />{/if}
            {#each group.commands as item (item.name)}
              {@const action = commandActionFor(item)}
              <DropdownMenu.Item variant={item.name === '/exit' ? 'destructive' : 'default'} onSelect={() => chooseMenuCommand(item)}>
                <action.icon class="size-4" />
                <span class="min-w-0 flex-1">
                  <span class="block">{action.label}</span>
                </span>
                <span class="font-mono text-xs text-muted-foreground">{item.name}</span>
              </DropdownMenu.Item>
            {/each}
          {/each}
        </DropdownMenu.Content>
      </DropdownMenu.Root>
    </div>
  {/if}
{/snippet}

{#snippet composerPrefix()}
  {@render prefix?.()}
  {#if controller.workflowReferences.length}
    <WorkflowReferenceChips
      references={controller.workflowReferences}
      details={controller.workflowDetails}
      pulse={controller.workflowReferencePulse}
      disabled={disabled || busy || controller.sending}
      onremove={controller.removeWorkflowReference}
      onopen={onWorkflowOpen}
    />
  {/if}
{/snippet}

{#snippet composerContext(id: string)}
  {#if topicTitle || hasPrefix}
    <div class="col-span-3 row-start-1 mx-4 mt-3 flex min-w-0 flex-col gap-1">
      {#if topicTitle}<TopicComposerCaption onclose={() => onSelectTopic?.()} title={topicTitle} {id} />{/if}
      {@render composerPrefix()}
    </div>
  {/if}
{/snippet}

{#if header || visibleMenuGroups.length > 0}
  <div class="mb-1 flex min-w-0 items-center justify-end gap-2">
    {@render header?.()}
    {@render actions()}
  </div>
{/if}

{@render tray?.()}

<PromptInput.Root bind:ref={composerForm} class={cn('relative', cancelStyle, tray && 'z-1', compact ? 'grid w-full grid-cols-[auto_minmax(0,1fr)_auto] items-center' : 'w-full', dropHighlighted && 'border-primary ring-3 ring-primary/20')} onSubmit={() => submit()}>
  {@render composerContext(captionId)}
  {#if controller.uploads}
    <div class={compact ? 'col-span-3 row-start-2' : 'contents'}>
      <UploadAttachments bind:this={uploadPicker} draft={controller.uploads} disabled={disabled || busy || controller.sending} />
    </div>
  {/if}
  <PromptInput.Body class={compact ? 'col-start-2 row-start-3' : undefined} onpastecapture={pasteFiles}>
    <div bind:this={inlineInput} class="relative">
      <ChatCommandInput voicePreview={voice.preview} onTextPaste={controller.reviewPaste} {topics} {mentions} topicCreation={controller.topicCreation} {onSelectTopic} history={controller.history} bind:this={editor} id={inputId} describedBy={topicTitle ? captionId : undefined} bind:value {hasPrefix} onRemovePrefix={removePrefixItem} {commands} onCommand={controller.executeCommand} {workspaceId} {placeholder} {disabled} {mentionIdentities} shortcutFocusTarget {autofocus} onkeydown={handleKeydown} onfocus={onFocus} class={cn('no-scrollbar', fullscreen ? (compact ? 'pl-1.5 pr-0' : 'px-4') : 'min-h-14 px-4 py-4')} />
      {#if fullscreen && !compact}
        <Button type="button" variant="ghost" size="icon-sm" class="absolute right-1 top-1 sm:hidden" aria-label={$t('chat.expandComposer')} onclick={() => void openFullscreen()}>
          <ArrowsOutIcon class="size-4" />
        </Button>
      {/if}
    </div>
  </PromptInput.Body>
  <div class={compact ? 'col-span-3 row-start-4' : 'contents'}>
    {#if command?.disabledReason}<p role="status" class="px-4 pb-2 text-xs text-muted-foreground">{command.disabledReason}</p>{/if}
  </div>
  <PromptInput.Toolbar class={compact ? 'contents' : cn(fullscreen && 'px-1.5 pb-1.5', controller.uploads ? 'pt-0' : 'justify-end pt-0')}>
    <div class={compact ? 'col-start-1 row-start-3 py-1.5 pl-1.5' : 'contents'}>
      {@render uploadButton(uploadPicker)}
    </div>
    <div class={compact ? 'col-start-3 row-start-3 p-1.5' : 'contents'}>
      {@render primaryAction()}
    </div>
  </PromptInput.Toolbar>
</PromptInput.Root>

{#if fullscreen}
  <Dialog.Root bind:open={fullscreenOpen}>
    <ResponsiveDialog mode="fullscreen" class="overflow-hidden sm:hidden" showCloseButton={false}>
      <Dialog.Header class="shrink-0">
        <div class="flex items-center justify-between gap-2">
          <Dialog.Title>{$t('chat.expandedComposer')}</Dialog.Title>
          <div class="flex shrink-0 items-center gap-2">
            {@render actions()}
            <Button type="button" variant="ghost" size="icon-sm" class="touch-target:size-11" aria-label={$t('chat.closeExpandedComposer')} onclick={() => (fullscreenOpen = false)}>
              <ArrowsInIcon class="size-4" />
            </Button>
          </div>
        </div>
        <Dialog.Description>{$t('chat.longerFollowUp')}</Dialog.Description>
      </Dialog.Header>

      <PromptInput.Root class={cn(cancelStyle, 'relative mt-2 flex min-h-0 w-full flex-1 flex-col shadow-none')} onSubmit={submitAndCloseFullscreen}>
        {@render composerContext(captionId + "-expanded")}
        {#if controller.uploads}<UploadAttachments bind:this={fullscreenUploadPicker} draft={controller.uploads} disabled={disabled || busy || controller.sending} />{/if}
        <PromptInput.Body class="min-h-0 flex-1" onpastecapture={pasteFiles}>
          <ChatCommandInput voicePreview={voice.preview} onTextPaste={controller.reviewPaste} {topics} {mentions} topicCreation={controller.topicCreation} {onSelectTopic} history={controller.history} bind:this={fullscreenEditor} describedBy={topicTitle ? captionId + "-expanded" : undefined} bind:value {hasPrefix} onRemovePrefix={removePrefixItem} {commands} commandSide="bottom" onCommand={controller.executeCommand} {workspaceId} {placeholder} {disabled} {mentionIdentities} shortcutFocusTarget autofocus onkeydown={handleKeydown} onfocus={onFocus} class={cn('h-full min-h-[52px] overscroll-contain pr-2', topicTitle && 'pl-4')} />
        </PromptInput.Body>
        {#if command?.disabledReason}<p role="status" class="pb-2 text-xs text-muted-foreground">{command.disabledReason}</p>{/if}
        <PromptInput.Toolbar class={controller.uploads ? 'shrink-0 pt-0' : 'shrink-0 justify-end pt-0'}>
          {@render uploadButton(fullscreenUploadPicker)}
          {@render primaryAction(true)}
        </PromptInput.Toolbar>
      </PromptInput.Root>
    </ResponsiveDialog>
  </Dialog.Root>
{/if}
