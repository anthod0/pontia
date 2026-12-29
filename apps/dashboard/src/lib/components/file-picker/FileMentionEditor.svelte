<script lang="ts">
  import { previewTranscript, type VoicePreview } from './voiceTranscript'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import { t } from '$lib/i18n';
  import { useDeviceRuntime } from '../../../device/context';
  import { onMount, tick } from 'svelte'
  import { Editor, Extension, type Extensions } from '@tiptap/core'
  import Document from '@tiptap/extension-document'
  import HardBreak from '@tiptap/extension-hard-break'
  import Paragraph from '@tiptap/extension-paragraph'
  import RotatingPlaceholder from './RotatingPlaceholder.svelte'
  import Placeholder from '@tiptap/extension-placeholder'
  import Text from '@tiptap/extension-text'
  import type { EditorView } from '@tiptap/pm/view'
  import { Plugin, PluginKey } from '@tiptap/pm/state'
  import { exitSuggestion, type SuggestionProps } from '@tiptap/suggestion'
  import * as Popover from '$lib/components/ui/popover'
  import FileIcon from 'phosphor-svelte/lib/FileIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import type { FilePickerFileView } from '../../../api/types'
  import { cn } from '$lib/utils.js'
  import { fileMentionAttributes, isFileMentionBoundary, promptDocumentFromText, promptTextFromDocument } from '../../file-picker/fileMention'
  import { createFileMentionExtension } from '../../file-picker/fileMentionExtension'
  import type { InputHistory } from '../../../features/chat/inputHistory'
  import { promptLineClass } from './promptLine'
  const device = useDeviceRuntime();
  const { fetchWorkspaceFilePickerEntries } = device.workspaceQueries;

  interface Props {
    voicePreview?: VoicePreview
    value: string
    history?: InputHistory
    workspaceId?: string | null
    disabled?: boolean
    placeholder?: string | string[]
    class?: string
    describedBy?: string
    id?: string
    onkeydown?: (event: KeyboardEvent) => void
    onTextPaste?: () => void
    onfocus?: (event: FocusEvent) => void
    shortcutFocusTarget?: boolean
    autofocus?: boolean
    mentionIdentities?: Map<string, FilePickerFileView>
    suggestionListId?: string
    activeSuggestionId?: string
    hasPrefix?: boolean
    onRemovePrefix?: () => void
    extensions?: Extensions
  }

  let {
    voicePreview,
    value = $bindable(''),
    history,
    workspaceId = null,
    disabled = false,
    placeholder = '',
    class: className,
    id,
    describedBy,
    onkeydown,
    onTextPaste,
    onfocus,
    shortcutFocusTarget = false,
    autofocus = false,
    mentionIdentities = new Map(),
    suggestionListId,
    activeSuggestionId,
    hasPrefix = false,
    onRemovePrefix,
    extensions = [],
  }: Props = $props()

  const firstPlaceholder = $derived(typeof placeholder === 'string' ? placeholder : placeholder[0])
  let composing = $state(false)

  const fileListId = $props.id()
  const suggestionPluginKey = new PluginKey('fileMentionSuggestion')

  let editorElement = $state<HTMLDivElement | null>(null)
  let listbox = $state<HTMLDivElement | null>(null)
  let editorState = $state<{ editor: Editor | null }>({ editor: null })
  let files = $state<FilePickerFileView[]>([])
  let open = $state(false)
  let loading = $state(false)
  let selectedIndex = $state(0)
  let currentQuery = $state('')
  let chooseSuggestion: ((file: FilePickerFileView) => void) | null = null
  const recording = $derived(!!voicePreview)
  let autofocusHandled = false
  let initialFocusHandled = false

  export function getEditor() {
    return editorState.editor
  }

  export function focusEnd(): void {
    editorState.editor?.commands.focus('end', { scrollIntoView: false })
  }

  function closePicker(): void {
    open = false
    loading = false
    files = []
    selectedIndex = 0
    currentQuery = ''
    chooseSuggestion = null
  }

  function updatePicker(props: SuggestionProps): void {
    if (props.query !== currentQuery) selectedIndex = 0
    currentQuery = props.query
    files = props.items as FilePickerFileView[]
    loading = props.loading
    chooseSuggestion = (file) => props.command(file)
    open = true
  }

  function dismissPicker(): void {
    const editor = editorState.editor
    if (editor) exitSuggestion(editor.view, suggestionPluginKey)
    closePicker()
  }

  async function choose(file: FilePickerFileView): Promise<void> {
    chooseSuggestion?.(file)
    await tick()
    editorState.editor?.commands.focus()
  }

  async function scrollSelectedIntoView(): Promise<void> {
    await tick()
    listbox
      ?.querySelector(`[data-file-suggestion-index="${selectedIndex}"]`)
      ?.scrollIntoView({ block: 'nearest' })
  }

  function moveSelection(delta: number): void {
    selectedIndex = files.length ? (selectedIndex + delta + files.length) % files.length : 0
    void scrollSelectedIntoView()
  }

  function deleteAdjacentMention(): boolean {
    const editor = editorState.editor
    if (!editor) return false
    const { selection } = editor.state
    if (!selection.empty) return false

    const directNode = selection.$from.nodeBefore
    if (directNode?.type.name === 'mention') {
      return editor.commands.deleteRange({ from: selection.from - directNode.nodeSize, to: selection.from })
    }
    if (!directNode?.isText || directNode.text !== ' ') return false

    const beforeSpace = selection.from - directNode.nodeSize
    const mention = editor.state.doc.resolve(beforeSpace).nodeBefore
    if (mention?.type.name !== 'mention') return false
    return editor.commands.deleteRange({ from: beforeSpace - mention.nodeSize, to: selection.from })
  }

  function removePrefixAtStart(): boolean {
    const editor = editorState.editor
    if (!hasPrefix || !onRemovePrefix || !editor) return false
    // Home can move the browser caret before ProseMirror receives selectionchange.
    const caret = editor.view.dom.ownerDocument.getSelection()
    if (caret?.anchorNode && editor.view.dom.contains(caret.anchorNode)) {
      if (!caret.isCollapsed || editor.view.posAtDOM(caret.anchorNode, caret.anchorOffset) !== 1) return false
    } else if (!editor.state.selection.empty || editor.state.selection.from !== 1) return false
    editor.commands.setTextSelection(1)
    onRemovePrefix()
    return true
  }

  function atHistoryEdge(view: EditorView, up: boolean): boolean {
    const { doc, selection } = view.state
    let pos = selection.from
    const caret = view.dom.ownerDocument.getSelection()
    // Native caret movement can precede ProseMirror's selectionchange transaction.
    if (caret?.anchorNode && view.dom.contains(caret.anchorNode)) {
      if (!caret.isCollapsed) return false
      pos = view.posAtDOM(caret.anchorNode, caret.anchorOffset)
    } else if (!selection.empty) return false

    const edge = up ? 1 : doc.content.size - 1
    if (pos === edge) return true
    const between = doc.textBetween(Math.min(pos, edge), Math.max(pos, edge), '\n',
      node => node.type.name === 'hardBreak' ? '\n' : '')
    if (between.includes('\n')) return false
    const boundary = view.coordsAtPos(edge)
    const cursor = view.coordsAtPos(pos)
    const middle = (cursor.top + cursor.bottom) / 2
    return middle >= boundary.top && middle <= boundary.bottom
  }

  function handleEditorKeyDown(_view: unknown, event: KeyboardEvent): boolean {
    if (event.isComposing || event.keyCode === 229) return false
    if (event.key === 'Backspace' && (removePrefixAtStart() || deleteAdjacentMention())) {
      event.preventDefault()
      return true
    }
    if (open) {
      if (event.key === 'ArrowDown') {
        event.preventDefault()
        moveSelection(1)
        return true
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault()
        moveSelection(-1)
        return true
      }
      if ((event.key === 'Enter' || event.key === 'Tab') && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && files[selectedIndex]) {
        event.preventDefault()
        void choose(files[selectedIndex])
        return true
      }
      if (event.key === 'Escape') {
        event.preventDefault()
        dismissPicker()
        return true
      }
    }

    return false
  }

  function editorClass(): string {
    return cn(
      'tiptap-prompt block max-h-48 w-full overflow-y-auto border-0 bg-transparent px-2 outline-none focus-visible:ring-0',
      promptLineClass,
      className,
    )
  }

  function promptDocument() {
    return promptDocumentFromText(value, mentionIdentities, extensions.some(extension => extension.name === 'chatMention'))
  }

  onMount(() => {
    if (!editorElement) return

    const editor = new Editor({
      element: editorElement,
      extensions: [
        Document,
        Paragraph,
        Text,
        HardBreak,
        Placeholder.configure({ showOnlyWhenEditable: false, placeholder: () => !disabled && typeof placeholder === 'string' ? placeholder : '' }),
        ...extensions,
        Extension.create({
          name: 'promptKeyboard',
          // Suggestions run before submission; submission runs before Tiptap's Enter keymap.
          priority: 150,
          addProseMirrorPlugins: () => [new Plugin({
            props: {
              handleKeyDown: (view, event) => {
                if (history && !disabled && !open && !suggestionListId) {
                  const next = history.navigate(event, value, up => atHistoryEdge(view, up))
                  if (next !== undefined) {
                    value = next
                    return true
                  }
                }
                const previousValue = value
                onkeydown?.(event)
                if (event.defaultPrevented && value !== previousValue) {
                  queueMicrotask(() => editorState.editor?.commands.focus('end'))
                }
                return event.defaultPrevented
              },
            },
          })],
        }),
        createFileMentionExtension({
          pluginKey: suggestionPluginKey,
          identities: mentionIdentities,
          enabled: () => Boolean(workspaceId && !disabled),
          search: async (query, signal) => {
            if (!workspaceId) return []
            const result = await fetchWorkspaceFilePickerEntries(workspaceId, query, { limit: 20, signal })
            return result.files
          },
          onSuggestion: updatePicker,
          onSuggestionExit: closePicker,
        }),
      ],
      content: promptDocument(),
      editable: !disabled,
      editorProps: {
        attributes: {
          ...(id ? { id } : {}),
          role: 'textbox',
          'aria-multiline': 'true',
          'aria-placeholder': firstPlaceholder,
          placeholder: firstPlaceholder,
          ...(shortcutFocusTarget ? { 'data-chat-shortcut-focus-target': 'true' } : {}),
          class: editorClass(),
        },
        handleKeyDown: handleEditorKeyDown,
        handleDOMEvents: {
          compositionstart: () => { composing = true; return false },
          compositionend: () => { composing = false; return false },
          beforeinput: (_view, event) => {
            if (event.inputType !== 'deleteContentBackward' || event.isComposing || !removePrefixAtStart()) return false
            event.preventDefault()
            return true
          },
          blur: () => { history?.blur(value); return false },
          focus: (_view, event) => {
            if (autofocus && !initialFocusHandled) {
              initialFocusHandled = true
              queueMicrotask(focusEnd)
            }
            onfocus?.(event as FocusEvent)
            return false
          },
        },
      },
      onUpdate: ({ editor, transaction }) => {
        const nextValue = promptTextFromDocument(editor.getJSON())
        if (nextValue === value) return
        value = nextValue
        if (transaction.getMeta('paste')) onTextPaste?.()
      },
    })

    if (shortcutFocusTarget) editor.view.dom.addEventListener('quote-file', event => {
      if (!editor.isEditable) return
      const file = (event as CustomEvent<FilePickerFileView>).detail
      mentionIdentities.set(file.path, file)
      const previous = editor.state.selection.$from.nodeBefore
      const space = previous && previous.type.name !== 'hardBreak' && (!previous.isText || !isFileMentionBoundary(previous.text?.at(-1)))
      editor.chain().focus().insertContent([
        ...(space ? [{ type: 'text', text: ' ' }] : []),
        { type: 'mention', attrs: fileMentionAttributes(file) },
        { type: 'text', text: ' ' },
      ]).run()
    })
    editorState.editor = editor
    editor.commands.setTextSelection(editor.state.doc.content.size - 1)

    return () => {
      editor.destroy()
      editorState.editor = null
    }
  })

  $effect(() => {
    const editor = editorState.editor
    if (!editor) return
    const nextClass = editorClass()
    const { editorProps } = editor.options
    if (editorProps.attributes && typeof editorProps.attributes === 'object' && editorProps.attributes.class === nextClass) return
    editor.setOptions({ editorProps: { ...editorProps, attributes: { ...editorProps.attributes, class: nextClass } } })
  })

  $effect(() => {
    const editor = editorState.editor
    if (!editor) return
    editor.view.dom.setAttribute('aria-label', firstPlaceholder)
    editor.view.dom.setAttribute('aria-placeholder', firstPlaceholder)
    editor.view.dom.setAttribute('placeholder', firstPlaceholder)
    editor.view.dispatch(editor.state.tr)
  })

  $effect(() => {
    const editor = editorState.editor
    if (!editor) return
    const fileOptionId = files[selectedIndex] ? `${fileListId}-${selectedIndex}` : undefined
    for (const [name, value] of [
      ['aria-describedby', describedBy],
      ['aria-controls', open ? fileListId : suggestionListId],
      ['aria-activedescendant', open ? fileOptionId : activeSuggestionId],
    ] as const) {
      if (value) editor.view.dom.setAttribute(name, value)
      else editor.view.dom.removeAttribute(name)
    }
  })

  $effect(() => {
    const editor = editorState.editor
    if (!editor) return
    editor.setEditable(!disabled && !recording, false)
    if (recording) {
      editor.view.dom.tabIndex = -1
      editor.view.dom.setAttribute('aria-readonly', 'true')
      dismissPicker()
    } else {
      editor.view.dom.removeAttribute('aria-readonly')
    }
    editor.view.dom.setAttribute('aria-disabled', String(disabled))
    if (disabled || !workspaceId) dismissPicker()
    if (autofocus && !autofocusHandled && !disabled) {
      autofocusHandled = true
      focusEnd()
    }
  })

  $effect(() => {
    const editor = editorState.editor
    if (!editor) return
    if (voicePreview) previewTranscript(editor, voicePreview)
    else previewTranscript(editor, undefined, true)
  })

  $effect(() => {
    const editor = editorState.editor
    if (!editor) return
    if (promptTextFromDocument(editor.getJSON()) === value) return
    editor.chain().setMeta('addToHistory', false).setContent(promptDocument(), { emitUpdate: false }).run()
    editor.commands.setTextSelection(editor.state.doc.content.size - 1)
  })
</script>

<div class="relative w-full">
  {#if Array.isArray(placeholder) && !value && !voicePreview && !composing && !disabled}
    <RotatingPlaceholder items={placeholder} class={cn('px-2', promptLineClass, className)} />
  {/if}
  <div bind:this={editorElement}></div>

  <Popover.Root {open} onOpenChange={(next) => { if (!next) dismissPicker() }}>
    <Popover.Content
      customAnchor={editorElement}
      side="top"
      align="start"
      alignOffset={8}
      sideOffset={8}
      trapFocus={false}
      class="w-[min(36rem,calc(100vw-3rem))] max-h-[min(16rem,var(--bits-popover-content-available-height))] overflow-auto overscroll-contain p-1"
      onOpenAutoFocus={(event) => event.preventDefault()}
      onCloseAutoFocus={(event) => event.preventDefault()}
      onInteractOutside={(event) => { if (editorElement?.contains(event.target as Node)) event.preventDefault() }}
    >
      <div bind:this={listbox} id={fileListId} role="listbox" aria-label={$t('files.suggestions')}>
        {#if loading && files.length === 0}
          <LoadingRows compact />
        {:else if files.length === 0}
          <div class="px-3 py-2 text-sm text-muted-foreground">{$t('files.noMatches')}</div>
        {:else}
          {#each files as file, index (file.path)}
            <button
              type="button"
              class={`flex w-full min-w-0 items-center gap-2 rounded-tooltip px-3 py-2 text-left text-sm ${index === selectedIndex ? 'bg-accent text-accent-foreground' : 'hover:bg-accent hover:text-accent-foreground'}`}
              id={`${fileListId}-${index}`}
              tabindex={-1}
              role="option"
              aria-selected={index === selectedIndex}
              data-file-suggestion-index={index}
              onmouseenter={() => (selectedIndex = index)}
              onmousedown={(event) => { event.preventDefault(); void choose(file) }}
            >
              {#if file.kind === 'directory'}
                <FolderIcon class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
              {:else}
                <FileIcon class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
              {/if}
              <span class="min-w-0 truncate">@{file.path}</span>
            </button>
          {/each}
        {/if}
      </div>
    </Popover.Content>
  </Popover.Root>
</div>

<style>
  :global(.tiptap-prompt p) {
    margin: 0;
  }

  :global(.tiptap-prompt p.is-editor-empty:first-child) {
    position: relative;
  }

  :global(.tiptap-prompt p.is-editor-empty:first-child:not(:has(.ProseMirror-widget))::before) {
    color: var(--muted-foreground);
    content: attr(data-placeholder);
    inset: 0;
    overflow: hidden;
    pointer-events: none;
    position: absolute;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  :global(.tiptap-prompt[aria-disabled='true']) {
    cursor: not-allowed;
    opacity: 0.5;
  }

  @media (hover: hover) {
    :global(.tiptap-prompt [data-mention]:hover) {
      background-color: color-mix(in srgb, var(--primary) 16%, transparent);
      border-color: color-mix(in srgb, var(--primary) 35%, transparent);
    }
  }

  :global(.tiptap-prompt .ProseMirror-selectednode:has([data-mention])) {
    outline: none;
  }

  :global(.tiptap-prompt .ProseMirror-selectednode [data-mention]) {
    border-color: var(--primary);
    background-color: color-mix(in srgb, var(--primary) 20%, transparent);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--primary) 20%, transparent);
  }
</style>
