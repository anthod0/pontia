<script module lang="ts">
  import type { Members, SelfTriggerRequest } from './types'
  import { rosterRows, humanAvatar } from './MembersPanel.svelte'
  import type { DashboardHost } from '../../device/hostContext'
  import { useCowork } from './context'
  export function mentionCandidates(
    members: Members,
    online: string[],
    myId: string | null,
    query: string,
  ) {
    return rosterRows(members, online, myId)
      .filter((row) => row.name.toLowerCase().includes(query.toLowerCase()))
      .slice(0, 5)
  }
  export async function sendChannelMessage(
    access: ReturnType<typeof useCowork>,
    host: DashboardHost,
    teamId: string,
    path: string,
    body: string,
    mentions: { target_kind: 'user' | 'team_bot'; target_id: string }[],
  ) {
    const res = await access.cowork<{ self_trigger_requests?: SelfTriggerRequest[] }>(path, {
      body,
      mentions,
    })
    return Promise.all(
      (res.self_trigger_requests ?? []).map((req) => access.deliverSelfTrigger(host, teamId, req)),
    )
  }
</script>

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
  import { mount, onMount, unmount } from 'svelte'
  import { Button } from '$lib/components/ui/button'
  import { toast } from 'svelte-sonner'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { useDashboardHost } from '../../device/hostContext'
  const host = useDashboardHost()

  let {
    path,
    teamId,
    label,
    members,
    onlineUserIds,
    refresh,
  }: {
    path: string
    teamId: string
    label: string
    onlineUserIds: string[]
    members: Members
    refresh: () => Promise<void>
  } = $props()
  const access = useCowork()
  const key = new PluginKey('coworkMention')
  let element: HTMLDivElement
  let editor: Editor
  let body = $state('')
  let selected = $state(0)
  let busy = $state(false)
  let suggestion = $state.raw<SuggestionProps | null>(null)
  const options = $derived(
    suggestion ? mentionCandidates(members, onlineUserIds, access.userId, suggestion.query) : [],
  )
  function update(props: SuggestionProps) {
    if (props.query !== suggestion?.query) selected = 0
    suggestion = props
  }
  function choose(candidate: ReturnType<typeof mentionCandidates>[number]) {
    suggestion?.command({ id: candidate.kind + ':' + candidate.id, label: candidate.name })
  }
  onMount(() => {
    editor = new Editor({
      element,
      extensions: [
        Document,
        Paragraph,
        Text,
        HardBreak,
        Placeholder.configure({ placeholder: '发消息到 ' + label }),
        Mention.extend({
          addNodeView() {
            return ({ node }) => {
              const dom = document.createElement('span')
              const [kind, id] = String(node.attrs.id).split(':')
              const bot = kind === 'team_bot' ? members.bots.find((b) => b.id === id) : undefined
              dom.className =
                'inline-flex items-center gap-1 rounded-chip px-1 ' +
                (kind === 'user' && id === access.userId
                  ? 'bg-warning/10 text-warning'
                  : 'bg-primary/10 text-primary')
              const avatar = bot
                ? mount(BotAvatar, {
                    target: dom,
                    props: {
                      shape: bot.avatar_shape ?? 'classic',
                      color: bot.avatar_color ?? 'aqua',
                      class: 'size-3.5',
                    },
                  })
                : null
              dom.append('@' + node.attrs.label)
              return {
                dom,
                destroy() {
                  if (avatar) void unmount(avatar)
                },
              }
            }
          },
        }).configure({
          HTMLAttributes: { class: 'rounded-chip bg-primary/10 px-1 text-primary' },
          suggestion: {
            pluginKey: key,
            allowSpaces: true,
            render: () => ({
              onStart: update,
              onUpdate: update,
              onExit: () => (suggestion = null),
              onKeyDown: ({ event, view }) => {
                if (event.isComposing) return false
                if (event.key === 'Escape') exitSuggestion(view, key)
                else if (!options.length) return false
                else if (event.key === 'Enter') choose(options[selected] ?? options[0])
                else if (event.key === 'ArrowUp' || event.key === 'ArrowDown')
                  selected =
                    (selected + (event.key === 'ArrowUp' ? -1 : 1) + options.length) % options.length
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
          'aria-label': '发消息到 ' + label,
          class: 'min-h-10 outline-none whitespace-pre-wrap break-words',
        },
      },
      onUpdate: ({ editor }) => (body = editor.getText({ blockSeparator: '\n' })),
    })
    return () => editor.destroy()
  })
  async function send() {
    if (!body.trim() || busy) return
    const mentions: { target_kind: 'team_bot' | 'user'; target_id: string }[] = []
    editor.state.doc.descendants((node) => {
      if (node.type.name === 'mention') {
        const [kind, id] = String(node.attrs.id).split(':')
        mentions.push({ target_kind: kind === 'user' ? 'user' : 'team_bot', target_id: id })
      }
    })
    busy = true
    editor.setEditable(false)
    try {
      const results = await sendChannelMessage(access, host, teamId, path, body, mentions)
      if (results.some((r) => !r.delivered && r.reason === 'offline'))
        toast.info('设备离线，上线后再发给 Bot')
      if (results.some((r) => !r.delivered && r.reason === 'error'))
        toast.error('投递失败，请在原消息下重试')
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

<div
  class="relative mx-auto mb-4 flex w-full max-w-3xl items-end gap-2 rounded-composer border bg-card p-3"
>
  {#if options.length}<div
      class="absolute bottom-full left-0 mb-2 w-90 rounded-panel border bg-card p-2 shadow-md"
    >
      <p class="px-2 text-xs text-muted-foreground">成员</p>
      {#each options as candidate, i (candidate.kind + candidate.id)}
        {@const query = suggestion?.query ?? ''}
        {@const match = candidate.name.toLowerCase().indexOf(query.toLowerCase())}
        <button
          class="flex h-9 w-full items-center gap-2 rounded-field px-2 text-left"
          class:bg-muted={i === selected}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => choose(candidate)}
        >
          {#if candidate.bot}<BotAvatar
              shape={candidate.bot.avatar_shape ?? 'classic'}
              color={candidate.bot.avatar_color ?? 'aqua'}
              class="size-6"
            />
          {:else}{@render humanAvatar(candidate.member, 'size-6')}{/if}
          <span>
            {candidate.name.slice(0, match)}<strong class="text-primary">
              {candidate.name.slice(match, match + query.length)}
            </strong>{candidate.name.slice(match + query.length)}
          </span>{#if candidate.tag}<small class="rounded-field bg-muted px-1">{candidate.tag}</small>{/if}
          {#if candidate.bot && candidate.online}<small class="ml-auto">
              {candidate.bot.work_status === 'processing' ? '处理中' : '空闲'}
            </small>
          {:else}<span
              aria-label={candidate.online ? '在线' : '离线'}
              role="img"
              class={['ml-auto size-2 rounded-chip', candidate.online ? 'bg-success' : 'bg-muted-foreground']}
            ></span>{/if}
        </button>{/each}
      <small class="text-muted-foreground">↑ ↓ 选择 · Enter 插入 · Esc 关闭</small>
    </div>{/if}
  <Button
    size="sm"
    variant="ghost"
    aria-label="提及成员或 Bot"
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
