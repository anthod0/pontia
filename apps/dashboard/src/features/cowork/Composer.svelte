<script lang="ts">
  import { Editor } from '@tiptap/core'
  import Document from '@tiptap/extension-document'
  import HardBreak from '@tiptap/extension-hard-break'
  import Mention from '@tiptap/extension-mention'
  import Paragraph from '@tiptap/extension-paragraph'
  import Placeholder from '@tiptap/extension-placeholder'
  import Text from '@tiptap/extension-text'
  import { exitSuggestion, type SuggestionProps } from '@tiptap/suggestion'
  import { PluginKey } from '@tiptap/pm/state'
  import { onMount } from 'svelte'
  import { Button } from '$lib/components/ui/button'
  import { toast } from 'svelte-sonner'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import type { Members } from './types'
  import { useCowork } from './context'

  let { path, members, refresh }: { path: string; members: Members; refresh: () => Promise<void> } = $props()
  const access = useCowork()
  const key = new PluginKey('teamBot')
  let element: HTMLDivElement
  let editor: Editor
  let body = $state('')
  let selected = $state(0)
  let busy = $state(false)
  let suggestion = $state.raw<SuggestionProps | null>(null)
  const options = $derived((suggestion?.items ?? []) as Members['bots'])
  function update(props: SuggestionProps) {
    if (props.query !== suggestion?.query) selected = 0
    suggestion = props
  }
  function choose(bot: Members['bots'][number]) {
    suggestion?.command({ id: bot.id, label: bot.name })
  }
  onMount(() => {
    editor = new Editor({
      element,
      extensions: [
        Document,
        Paragraph,
        Text,
        HardBreak,
        Placeholder.configure({ placeholder: '发消息到 #general' }),
        Mention.configure({
          HTMLAttributes: { class: 'rounded-full bg-primary/10 px-1 text-primary' },
          suggestion: {
            pluginKey: key,
            allowSpaces: true,
            items: ({ query }) =>
              members.bots.filter((b) => b.name.toLowerCase().includes(query.toLowerCase())).slice(0, 5),
            render: () => ({
              onStart: update,
              onUpdate: update,
              onExit: () => (suggestion = null),
              onKeyDown: ({ event, view }) => {
                if (event.isComposing || !options.length) return false
                if (event.key === 'Escape') exitSuggestion(view, key)
                else if (event.key === 'Enter') choose(options[selected] ?? options[0])
                else if (event.key === 'ArrowUp' || event.key === 'ArrowDown')
                  selected = (selected + (event.key === 'ArrowUp' ? -1 : 1) + options.length) % options.length
                else return false
                return true
              },
            }),
          },
        }),
      ],
      editorProps: {
        attributes: {
          role: 'textbox',
          'aria-label': '发消息到 #general',
          class: 'min-h-10 outline-none whitespace-pre-wrap break-words',
        },
      },
      onUpdate: ({ editor }) => (body = editor.getText({ blockSeparator: '\n' })),
    })
    return () => editor.destroy()
  })
  async function send() {
    if (!body.trim() || busy) return
    const mentions: { target_kind: 'team_bot'; target_id: string }[] = []
    editor.state.doc.descendants((node) => {
      if (node.type.name === 'mention') mentions.push({ target_kind: 'team_bot', target_id: node.attrs.id })
    })
    busy = true
    editor.setEditable(false)
    try {
      await access.cowork(path, { body, mentions })
      editor.commands.clearContent()
      await refresh()
    } catch (e) {
      toast.error(String(e))
    } finally {
      busy = false
      editor.setEditable(true)
    }
  }
</script>

<div class="relative mx-auto mb-4 flex w-full max-w-3xl items-end gap-2 rounded-composer border bg-card p-3">
  {#if options.length}<div
      class="absolute bottom-full left-0 mb-2 w-90 rounded-panel border bg-card p-2 shadow-md"
    >
      <p class="px-2 text-xs text-muted-foreground">成员</p>
      {#each options as bot, i (bot.id)}<button
          class="flex h-9 w-full items-center gap-2 rounded-field px-2 text-left"
          class:bg-muted={i === selected}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => choose(bot)}
        >
          <BotAvatar shape="classic" color="aqua" class="size-6" />{bot.name}<small
            class="rounded-field bg-muted px-1"
          >
            {bot.owner_user_id === access.userId
              ? '你的 Bot'
              : (members.members.find((m) => m.user_id === bot.owner_user_id)?.display_name ?? '成员') +
                ' 的 Bot'}
          </small>
        </button>{/each}
      <small class="text-muted-foreground">↑ ↓ 选择 · Enter 插入 · Esc 关闭</small>
    </div>{/if}
  <Button
    size="sm"
    variant="ghost"
    aria-label="提及团队 Bot"
    disabled={busy}
    onclick={() => editor.chain().focus().insertContent('@').run()}
  >
    @
  </Button>
  <div
    bind:this={element}
    class="min-w-0 flex-1 text-sm [&_.is-editor-empty:first-child]:before:pointer-events-none [&_.is-editor-empty:first-child]:before:float-left [&_.is-editor-empty:first-child]:before:text-muted-foreground [&_.is-editor-empty:first-child]:before:content-[attr(data-placeholder)]"
  ></div>
  <Button size="sm" disabled={busy || !body.trim() || body.length > 16000} onclick={send}>发送 ↑</Button>
</div>
