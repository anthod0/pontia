<script lang="ts">
  import { createChatMentionExtension, type ChatMentionSuggestion } from '$lib/chatMentionExtension'
  import { canMention, type ChatMention } from '$lib/chatMention'
  import ChatMentionLabel from '$lib/components/ChatMentionLabel.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import type { ComposerTopicCreation } from '../../features/chat/composer.svelte'
  import { t } from '$lib/i18n';
  import { tick, type ComponentProps } from 'svelte'
  import { voiceTranscript } from '$lib/components/file-picker/voiceTranscript'
  import { supportsVoiceInput } from '$lib/voice'
  import FileMentionEditor from '$lib/components/file-picker/FileMentionEditor.svelte'
  import * as Popover from '$lib/components/ui/popover/index.js'
  import { Button } from '$lib/components/ui/button/index.js'
  import { PluginKey } from '@tiptap/pm/state'
  import { exitSuggestion } from '@tiptap/suggestion'
  import type { BotTopicRef } from '../../api/types'
  import { createChatTopicExtension, type ChatTopicSuggestion } from '$lib/chatTopicExtension'
  import type { ChatCommand } from '$lib/chatCommands'
  import { createChatCommandExtension, type ChatCommandSuggestion } from '$lib/chatCommandExtension'

  let {
    value = $bindable(''),
    mentions,
    topics,
    topicCreation,
    onSelectTopic,
    commands,
    onCommand,
    onfocus,
    disabled = false,
    commandSide = 'top',
    ...editorProps
  }: ComponentProps<typeof FileMentionEditor> & {
    topicCreation?: ComposerTopicCreation
    mentions?: ChatMention[]
    topics?: BotTopicRef[]
    onSelectTopic?: (id: string) => void
    commands: ChatCommand[]
    onCommand: (command: ChatCommand) => void
    commandSide?: 'top' | 'bottom'
  } = $props()

  const voiceExtensions = supportsVoiceInput() ? [voiceTranscript] : []
  const componentId = $props.id()
  const listId = `${componentId}-commands`
  let anchor = $state<HTMLDivElement | null>(null)
  let editor = $state<FileMentionEditor | null>(null)
  let focused = $state(false)
  const pluginKey = new PluginKey('chatCommandSuggestion')
  let suggestion = $state.raw<ChatCommandSuggestion | null>(null)
  let selectedIndex = $state(0)
  const query = $derived(suggestion?.query)
  const topicKey = new PluginKey('chatTopicSuggestion')
  let topicSuggestion = $state.raw<ChatTopicSuggestion | null>(null)
  const mentionKey = new PluginKey('chatMentionSuggestion')
  let mention = $state.raw<ChatMentionSuggestion | null>(null)
  function updateMention(next: ChatMentionSuggestion) {
    if (next.query !== mention?.query) selectedIndex = 0
    mention = next
  }
  const mentionExtension = createChatMentionExtension(mentionKey, () => mentions ?? [], () => ({
    onStart: updateMention,
    onUpdate: updateMention,
    onExit: () => { mention = null },
    onKeyDown: ({ event }) => handleKeydown(event),
  }))
  const createError = $derived(topicCreation?.error)
  const title = $derived(!mention && topicSuggestion && topicCreation && value === topicSuggestion.text && !/[\r\n]/.test(value)
    ? topicSuggestion.query.trim() : undefined)
  const titleLength = $derived(Array.from(title ?? '').length)
  const topicExtension = createChatTopicExtension({
    pluginKey: topicKey,
    onSelect: id => onSelectTopic?.(id),
    render: () => ({
      onStart: updateTopicSuggestion,
      onUpdate: updateTopicSuggestion,
      onExit: () => { topicSuggestion = null },
      onKeyDown: ({ event }) => handleKeydown(event),
    }),
  })
  function updateTopicSuggestion(next: ChatTopicSuggestion) {
    if (next.query !== topicSuggestion?.query) selectedIndex = 0
    topicSuggestion = next
  }
  const matches = $derived.by((): (ChatCommand | BotTopicRef | ChatMention)[] => {
    if (mention) {
      const keyword = mention.query.toLowerCase()
      return (mentions ?? []).filter(item => canMention(item.name) && item.name.toLowerCase().includes(keyword))
    }
    if (topicSuggestion) {
      const keyword = (title ?? topicSuggestion.query).toLowerCase()
      const filtered = (topics ?? []).filter(topic => topic.title.toLowerCase().includes(keyword))
      if (!title) return filtered
      const exact = filtered.findIndex(topic => topic.title.trim().toLowerCase() === keyword)
      if (exact > 0) filtered.unshift(...filtered.splice(exact, 1))
      return filtered
    }
    return query === undefined ? [] : commands.filter(command => command.name.startsWith(`/${query}`))
  })
  const first = $derived(matches[0])
  const exactId = $derived(title && first && 'id' in first && first.title.trim().toLowerCase() === title.toLowerCase() ? first.id : undefined)
  const showCreate = $derived(!!title && !exactId)
  const optionCount = $derived(matches.length + Number(showCreate))
  $effect(() => {
    if (exactId) selectedIndex = 0
    else if (selectedIndex >= optionCount) selectedIndex = 0
  })
  const createDisabled = $derived(!!topicCreation?.pending || topicCreation?.loading || titleLength > 60)
  const createLabel = $derived.by(() => {
    if (topicCreation?.pending) return $t('botTopics.creatingNamed', { title: topicCreation.pending })
    if (topicCreation?.loading) return $t('botTopics.loadingTopics')
    if (titleLength > 60) return $t('bots.createTopic')
    return $t(createError ? 'botTopics.retryNamed' : 'botTopics.createNamed', { title })
  })
  function chooseCreate() {
    if (!showCreate || createDisabled || !title) return
    selectedIndex = matches.length
    void topicCreation?.create(title)
  }
  const open = $derived(focused && !editorProps.voicePreview && !disabled && (mention !== null || topicSuggestion !== null || (suggestion !== null && matches.length > 0)))
  const extension = createChatCommandExtension({
    pluginKey,
    commands: () => commands,
    onCommand: (command) => onCommand(command),
    render: () => ({
      onStart: updateSuggestion,
      onUpdate: updateSuggestion,
      onExit: () => { suggestion = null },
      onKeyDown: ({ event }) => handleKeydown(event),
    }),
  })

  function updateSuggestion(next: ChatCommandSuggestion): void {
    if (next.query !== suggestion?.query) selectedIndex = 0
    suggestion = next
  }

  function dismiss(): void {
    if (mention) exitSuggestion(mention.editor.view, mentionKey)
    if (topicSuggestion) exitSuggestion(topicSuggestion.editor.view, topicKey)
    if (suggestion) exitSuggestion(suggestion.editor.view, pluginKey)
  }

  export function getEditor() {
    return editor?.getEditor()
  }

  export function focusEnd(): void {
    editor?.focusEnd()
  }

  function choose(item: ChatCommand | BotTopicRef | ChatMention, execute = true): void {
    if (!open || disabled) return
    if ('kind' in item) {
      mention?.command(item)
      return
    }
    if ('id' in item) {
      topicSuggestion?.command(item.id)
      return
    }
    if (item.disabledReason) return
    suggestion?.command({ command: item, execute })
  }

  function handleKeydown(event: KeyboardEvent): boolean {
    if (!open || event.isComposing || event.keyCode === 229 || event.shiftKey || event.ctrlKey || event.metaKey || event.altKey) return false
    if (topicCreation?.pending && event.key === 'Enter') return true
    if (!optionCount) return false
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      selectedIndex = (selectedIndex + (event.key === 'ArrowDown' ? 1 : -1) + optionCount) % optionCount
      void tick().then(() => document.getElementById(`${listId}-${selectedIndex}`)?.scrollIntoView({ block: 'nearest' }))
      return true
    }
    if (showCreate && selectedIndex === matches.length && event.key === 'Enter') {
      chooseCreate()
      return true
    }
    const item = matches[selectedIndex]
    if (item && (event.key === 'Enter' || event.key === 'Tab')) {
      choose(item, event.key === 'Enter')
      return true
    }
    return false
  }
</script>

<div bind:this={anchor} onfocusout={(event) => {
  if (!anchor?.contains(event.relatedTarget as Node | null)) focused = false
}}>
  <FileMentionEditor
    bind:this={editor}
    bind:value
    {...editorProps}
    {disabled}
    suggestionListId={open ? listId : undefined}
    activeSuggestionId={open && selectedIndex < optionCount ? `${listId}-${selectedIndex}` : undefined}
    extensions={[extension, ...voiceExtensions, ...(topics ? [topicExtension] : []), ...(mentions ? [mentionExtension] : [])]}
    onfocus={(event) => { focused = true; onfocus?.(event) }}
  />
  <Popover.Root {open} onOpenChange={(next) => { if (!next) dismiss() }}>
    <Popover.Content
      customAnchor={anchor}
      trapFocus={false}
      side={commandSide}
      align="start"
      class="w-[min(28rem,calc(100vw-3rem))] max-h-[min(18rem,var(--bits-popover-content-available-height),calc(var(--visual-viewport-height)/2))] overflow-y-auto overscroll-contain gap-0 p-1"
      onOpenAutoFocus={(event) => event.preventDefault()}
      onCloseAutoFocus={(event) => event.preventDefault()}
      onInteractOutside={(event) => { if (anchor?.contains(event.target as Node)) event.preventDefault() }}
    >
      <div id={listId} role="listbox" aria-label={$t(mention ? 'bots.mention' : topicSuggestion ? 'botTopics.topics' : 'chat.commands')}>
        {#each matches as item, index (item)}
          <Button
            id={`${listId}-${index}`}
            variant="ghost"
            role="option"
            aria-selected={index === selectedIndex}
            disabled={'disabledReason' in item && Boolean(item.disabledReason)}
            tabindex={-1}
            class={`h-auto pointer-coarse:min-h-11 w-full justify-start text-left ${mention
              ? 'gap-2.5 px-2.5 py-1.5 aria-selected:bg-primary/10 aria-selected:text-primary aria-selected:hover:bg-primary/10'
              : 'gap-3 px-3 py-2 aria-selected:bg-accent aria-selected:text-accent-foreground'}`}
            onmouseenter={() => (selectedIndex = index)}
            onpointerdown={(event) => event.preventDefault()}
            onclick={() => choose(item)}
          >
            {#if 'kind' in item}
              <ChatMentionLabel mention={item} picker />
            {:else if 'id' in item}
              <span aria-hidden="true" class="text-muted-foreground">#</span>
              <span class="truncate">{item.title}</span>
            {:else}
              <span class="font-mono">{item.name}{item.name === '/rename' ? ' <name>' : ''}</span>
              <span class="whitespace-normal text-xs font-normal text-muted-foreground">{item.disabledReason ?? item.description}</span>
            {/if}
          </Button>
        {/each}
        {#if title === ''}
          <div class="px-3 py-2 text-xs text-muted-foreground">{$t('botTopics.createHint')}</div>
        {:else if showCreate}
          <div class:border-t={matches.length > 0} class="border-border">
            <Button
              id={`${listId}-${matches.length}`} variant="ghost" role="option" tabindex={-1}
              aria-selected={selectedIndex === matches.length} disabled={createDisabled}
              class={`h-auto pointer-coarse:min-h-11 w-full justify-start gap-3 px-3 py-2 text-left ${!createDisabled && selectedIndex === matches.length ? 'bg-accent text-accent-foreground' : ''}`}
              onmouseenter={() => (selectedIndex = matches.length)}
              onpointerdown={(event) => event.preventDefault()} onclick={chooseCreate}
            >
              <span aria-hidden="true">{createError ? '↻' : '+'}</span>
              <div class="min-w-0">
                {#if topicCreation?.loading && !topicCreation.pending}
                  <span class="sr-only">{createLabel}</span><Skeleton class="my-1 h-3 w-28"/>
                {:else}<span class="block truncate">{createLabel}</span>{/if}
                {#if titleLength > 60}<span class="block text-xs">{$t('botTopics.titleLimit', { count: titleLength })}</span>{/if}
              </div>
            </Button>
            {#if createError}<ErrorToast message={createError} />{/if}
          </div>
        {:else if !matches.length}
          <div class="px-3 py-2 text-sm text-muted-foreground">{$t('common.noMatchingOptions')}</div>
        {/if}
      </div>
    </Popover.Content>
  </Popover.Root>
</div>
