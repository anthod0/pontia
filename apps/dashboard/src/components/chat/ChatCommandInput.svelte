<script lang="ts">
  import { t } from '$lib/i18n';
  import { tick, type ComponentProps } from 'svelte'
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
    topics,
    onSelectTopic,
    commands,
    onCommand,
    onfocus,
    disabled = false,
    commandSide = 'top',
    ...editorProps
  }: ComponentProps<typeof FileMentionEditor> & {
    topics?: BotTopicRef[]
    onSelectTopic?: (id: string) => void
    commands: ChatCommand[]
    onCommand: (command: ChatCommand) => void
    commandSide?: 'top' | 'bottom'
  } = $props()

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
  const matches = $derived.by((): (ChatCommand | BotTopicRef)[] => {
    if (topicSuggestion) {
      const keyword = topicSuggestion.query.toLowerCase()
      return (topics ?? []).filter(topic => topic.title.toLowerCase().includes(keyword))
    }
    return query === undefined ? [] : commands.filter(command => command.name.startsWith(`/${query}`))
  })
  const open = $derived(focused && !disabled && (topicSuggestion !== null || (suggestion !== null && matches.length > 0)))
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
    if (topicSuggestion) exitSuggestion(topicSuggestion.editor.view, topicKey)
    if (suggestion) exitSuggestion(suggestion.editor.view, pluginKey)
  }

  export function focusEnd(): void {
    editor?.focusEnd()
  }

  function choose(item: ChatCommand | BotTopicRef, execute = true): void {
    if (!open || disabled) return
    if ('id' in item) {
      topicSuggestion?.command(item.id)
      return
    }
    if (item.disabledReason) return
    suggestion?.command({ command: item, execute })
  }

  function handleKeydown(event: KeyboardEvent): boolean {
    if (!open || event.isComposing || event.keyCode === 229 || event.shiftKey || event.ctrlKey || event.metaKey || event.altKey) return false
    if (!matches.length) return false
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      selectedIndex = (selectedIndex + (event.key === 'ArrowDown' ? 1 : -1) + matches.length) % matches.length
      void tick().then(() => document.getElementById(`${listId}-${selectedIndex}`)?.scrollIntoView({ block: 'nearest' }))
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
    activeSuggestionId={open && matches[selectedIndex] ? `${listId}-${selectedIndex}` : undefined}
    extensions={topics ? [extension, topicExtension] : [extension]}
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
      <div id={listId} role="listbox" aria-label={$t(topicSuggestion ? 'botTopics.topics' : 'chat.commands')}>
        {#each matches as item, index ('id' in item ? item.id : item.name)}
          <Button
            id={`${listId}-${index}`}
            variant="ghost"
            role="option"
            aria-selected={index === selectedIndex}
            disabled={'disabledReason' in item && Boolean(item.disabledReason)}
            tabindex={-1}
            class={`h-auto pointer-coarse:min-h-11 w-full justify-start gap-3 px-3 py-2 text-left ${index === selectedIndex ? 'bg-accent text-accent-foreground' : ''}`}
            onmouseenter={() => (selectedIndex = index)}
            onpointerdown={(event) => event.preventDefault()}
            onclick={() => choose(item)}
          >
            {#if 'id' in item}
              <span aria-hidden="true" class="text-muted-foreground">#</span>
              <span class="truncate">{item.title}</span>
            {:else}
              <span class="font-mono">{item.name}{item.name === '/rename' ? ' <name>' : ''}</span>
              <span class="whitespace-normal text-xs font-normal text-muted-foreground">{item.disabledReason ?? item.description}</span>
            {/if}
          </Button>
        {:else}
          <div class="px-3 py-2 text-sm text-muted-foreground">{$t('common.noMatchingOptions')}</div>
        {/each}
      </div>
    </Popover.Content>
  </Popover.Root>
</div>
