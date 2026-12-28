<script lang="ts">
  import VoiceSetup from '../../../components/chat/VoiceSetup.svelte'
  import VoiceAction from '../../../components/chat/VoiceAction.svelte'
  import { createVoiceComposer } from '../../../features/chat/voiceComposer.svelte'
  import type { ChatMention } from '$lib/chatMention'
  import type { Snippet } from 'svelte'
  import type { BotTopicRef, FilePickerFileView } from '../../../api/types'
  import ChatCommandInput from '../../../components/chat/ChatCommandInput.svelte'
  import { t } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { createComposer } from '../../../features/chat/composer.svelte'
  import type { ChatCommand } from '$lib/chatCommands'
  import UploadAttachments from '../../../components/chat/UploadAttachments.svelte'
  import StopIcon from 'phosphor-svelte/lib/StopIcon'
  import ComposerAddMenu from '../../../components/chat/ComposerAddMenu.svelte'
  import SecretInputDialog from '../../../components/chat/SecretInputDialog.svelte'
  import PaperPlaneTiltIcon from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import ArrowsOutIcon from 'phosphor-svelte/lib/ArrowsOutIcon'
  import WorkflowReferenceChips from '../../../features/workflows/WorkflowReferenceChips.svelte'
  let {
    value = $bindable(''),
    tray,
    prefix,
    onRemovePrefix,
    onWorkflowOpen,
    draftId,
    workspaceId,
    placeholder = $t(workspaceId !== undefined ? 'chat.taskPlaceholder' : 'bots.message'),
    mentions,
    topics,
    topicsLoading = false,
    onCreateTopic,
    onSelectTopic,
    topicTitle,
    autofocus = false,
    commands,
    busy,
    submitDisabled,
    onInterrupt,
    onSubmit,
  }: {
    value: string
    autofocus?: boolean
    topicsLoading?: boolean
    onCreateTopic?: (title: string) => Promise<string>
    mentions?: ChatMention[]
    topics?: BotTopicRef[]
    onSelectTopic?: (id: string) => void
    topicTitle?: string
    placeholder?: string | string[]
    workspaceId?: string
    tray?: Snippet
    prefix?: Snippet<[Snippet?]>
    onRemovePrefix?: () => void
    onWorkflowOpen?: (workflowId: string) => void
    draftId: string
    commands: ChatCommand[]
    busy: boolean
    submitDisabled: boolean
    onInterrupt?: () => void
    onSubmit: (text: string) => Promise<boolean>
  } = $props()
  const captionId = $props.id()
  const stack = useMobileStack()!
  let expanded = $state(false)
  const controller = createComposer({
    get topicsLoading() { return topicsLoading },
    get onCreateTopic() { return onCreateTopic },
    onSelectTopic: id => selectTopic(id),
    get value() {
      return value
    },
    set value(next) {
      value = next
    },
    get draftId() {
      return draftId
    },
    get retainDraft() {
      return workspaceId !== undefined
    },
    get commands() {
      return commands
    },
    get busy() {
      return busy
    },
    get submitDisabled() {
      return submitDisabled
    },
    onSubmit: (text) => onSubmit(text),
    closeExpanded: () => {
      if (expanded) stack.back()
    },
  })
  const mentionIdentities = new Map<string, FilePickerFileView>()
  const hasPrefix = $derived(Boolean(prefix) || controller.workflowReferences.length > 0)
  let inlineInput = $state<ChatCommandInput>()
  let expandedInput = $state<ChatCommandInput>()
  let picker = $state<UploadAttachments>()
  let height = $state(0)
  const showExpand = $derived(height > 72)
  const voiceDisabled = $derived(busy || controller.sending)
  const voice = createVoiceComposer({
    editor: () => (expanded ? expandedInput : inlineInput)?.getEditor(),
    history: () => controller.history,
    disabled: () => voiceDisabled,
    empty: () => value === '',
    mobile: {
      send(text) {
        value = text
        if (submit() && expanded && !controller.command) stack.back()
      },
    },
  })
  const primary = $derived(voice.action(!value.trim() && !controller.attachments.items.length && !controller.workflowReferences.length, !!onInterrupt))

  export function focusInput() {
    (expanded ? expandedInput : inlineInput)?.focusEnd()
  }
  export function submit() {
    return !voice.pending && controller.submit()
  }
  function paste(event: ClipboardEvent) {
    const data = event.clipboardData
    if (!data?.files.length || data.types.includes('text/rtf') || controller.uploadUnavailable) return
    event.preventDefault()
    void controller.uploads?.add(Array.from(data.files))
  }
  function selectTopic(id: string) {
    if (expanded) stack.back(() => onSelectTopic?.(id))
    else onSelectTopic?.(id)
  }
  function holdFocus(event: MouseEvent) {
    event.preventDefault()
  }
  function removePrefixItem() {
    if (!controller.removeLastWorkflowReference()) onRemovePrefix?.()
  }
</script>

{#if voice.setup}<VoiceSetup {voice}/>{/if}
{#if voice.supported}<span class="sr-only" role="status">{voice.status}</span>{/if}
{#if controller.detected}
  <SecretInputDialog open={true} suggestion={controller.detected} onConfirm={controller.finishReview} onDismiss={() => controller.finishReview()} onClose={focusInput} />
{/if}

{#snippet attachments()}
  {#if controller.uploads}<UploadAttachments
    bind:this={picker}
    draft={controller.uploads}
    disabled={busy || controller.sending}
  />{/if}
{/snippet}

{#snippet expandButton()}
  <button
    class={['mobile-icon', prefix ? 'mr-1 text-muted-foreground' : 'absolute right-1 top-1']}
    aria-label={$t('chat.expandComposer')}
    onclick={() => {
      expanded = true
      stack.open({
        content: editor,
        title: $t('chat.expandedComposer'),
        modal: true,
        dismiss: () => (expanded = false),
      })
    }}><ArrowsOutIcon class="size-4" /></button
  >
{/snippet}

{#snippet composerPrefix(fullscreen: boolean)}
  {@const expand = !fullscreen && showExpand ? expandButton : undefined}
  {@render prefix?.(expand)}
  {#if controller.workflowReferences.length}
    <div class={!fullscreen ? ['ml-12', showExpand && !prefix ? 'mr-11' : 'mr-1.5'] : undefined}>
      <WorkflowReferenceChips
        references={controller.workflowReferences}
        details={controller.workflowDetails}
        pulse={controller.workflowReferencePulse}
        disabled={busy || controller.sending}
        mobile
        onremove={controller.removeWorkflowReference}
        onopen={onWorkflowOpen}
      />
    </div>
  {/if}
{/snippet}

{#snippet primaryAction(full: boolean)}
  {#if primary === 'voice'}
    <VoiceAction {voice} mobile disabled={voiceDisabled}/>
  {:else if primary === 'interrupt'}
    <button class="mobile-icon bg-destructive text-white" aria-label={$t('chat.interrupt')} disabled={busy} onmousedown={holdFocus} onclick={onInterrupt}><StopIcon class="size-4" weight="fill"/></button>
  {:else if full}
    <button class="min-h-11" disabled={controller.cannotSubmit} onclick={() => {
      if (submit() && !controller.command) stack.back()
    }}>{$t('common.send')}</button>
  {:else}
    <button
      class="mobile-icon shrink-0 bg-primary text-primary-foreground disabled:opacity-40"
      disabled={controller.cannotSubmit}
      aria-label={$t('common.send')}
      onmousedown={holdFocus}
      onclick={() => submit()}><PaperPlaneTiltIcon class="size-4" /></button
    >
  {/if}
{/snippet}

{#snippet editor()}
  <div class="flex h-full flex-col gap-2">
    {#if hasPrefix}
      <div class="mx-3 mt-1.5 flex min-w-0 flex-col gap-0.5">
        {@render composerPrefix(true)}
      </div>
    {/if}
    {#if topicTitle}{@render attachments()}{/if}
    <div class="min-h-0 flex-1 overflow-auto [&_[role=listbox]]:static" onpastecapture={paste}>
      <ChatCommandInput voicePreview={voice.preview} onTextPaste={controller.reviewPaste} {topics} {mentions} topicCreation={controller.topicCreation} onSelectTopic={selectTopic}
        history={controller.history}
        bind:this={expandedInput}
        describedBy={topicTitle ? captionId : undefined}
        bind:value
        {hasPrefix}
        onRemovePrefix={removePrefixItem}
        {workspaceId}
        {mentionIdentities}
        {commands}
        onCommand={controller.executeCommand}
        commandSide="bottom"
        autofocus
        {placeholder}
        class="min-h-32 max-h-none p-3"
      />
    </div>
    {@render primaryAction(true)}
  </div>
{/snippet}
{#if topicTitle}<span id={captionId} class="sr-only">{$t('bots.toTopic', { topic: topicTitle })}</span>{/if}
{#if !expanded || !topicTitle}{@render attachments()}{/if}
{@render tray?.()}
<div class={['mobile-glass relative flex flex-col rounded-composer p-1', tray && 'z-1']}>
  {#if hasPrefix}
    <div class={['flex min-w-0 flex-col gap-1', prefix ? 'mb-1 -mt-1' : 'mt-1.5']}>
      {@render composerPrefix(false)}
    </div>
  {/if}
  <div class={['flex items-end [&>.mobile-icon]:mb-0.5', showExpand && 'min-h-24']}>
    <ComposerAddMenu {voice} disabled={voice.pending || !!controller.uploadUnavailable} onSelectFile={() => picker?.choose()} onUpload={file => void controller.uploads?.add([file])} onConfirm={secret => controller.uploads?.addSecret(secret)} onClose={focusInput}/>
  <div class="min-w-0 flex-1 [&_[role=listbox]]:max-w-full" bind:clientHeight={height} onpastecapture={paste}>
    <ChatCommandInput voicePreview={voice.preview} onTextPaste={controller.reviewPaste} {topics} {mentions} topicCreation={controller.topicCreation} onSelectTopic={selectTopic}
      history={controller.history}
      bind:this={inlineInput}
      describedBy={topicTitle ? captionId : undefined}
      bind:value
      {hasPrefix}
      onRemovePrefix={removePrefixItem}
      {workspaceId}
      {mentionIdentities}
      {commands}
      onCommand={controller.executeCommand}
      shortcutFocusTarget
      {autofocus}
      {placeholder}
      class="no-scrollbar max-h-36 px-1"
    />
  </div>
  {#if showExpand && !prefix}{@render expandButton()}{/if}
  {@render primaryAction(false)}
  </div>
</div>
