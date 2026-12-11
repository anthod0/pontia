<script module lang="ts">
  import type { Members } from './types'
  import { rosterRows, humanAvatar } from './MembersPanel.svelte'
  import type { DashboardHost } from '../../device/hostContext'
  import { useCowork } from './context'
  export function mentionCandidates(
    members: Members, online: string[], myId: string | null, query: string, dmPeerId?: string | null,
  ) {
    return rosterRows(members, online, myId)
      .filter((row) => {
        if (dmPeerId === undefined) return true
        if (row.bot) return row.bot.owner_user_id === myId || row.bot.owner_user_id === dmPeerId
        return row.id === dmPeerId
      })
      .filter((row) => row.name.toLowerCase().includes(query.toLowerCase()))
      .slice(0, 5)
  }
  export async function sendChannelMessage(
    access: ReturnType<typeof useCowork>,
    host: DashboardHost,
    teamId: string,
    channelId: string,
    body: string,
    mentions: { target_kind: 'user' | 'team_bot'; target_id: string }[],
    attachmentIds: string[] = [],
  ) {
    const res = await access.api.sendMessage(teamId, channelId, {
      body,
      mentions,
      ...(attachmentIds.length && { attachment_ids: attachmentIds }),
    })
    // Writing attachments to the device requires confirmation in the inbox.
    const deliveries = attachmentIds.length ? [] : await Promise.all(
      (res.self_trigger_requests ?? []).map((req) => access.deliverSelfTrigger(host, teamId, req)),
    )
    return { seq: res.seq, deliveries }
  }
</script>

<script lang="ts">
  import { isAbortError } from '../../api/errors'
  import { showCoworkError } from './errorToast'
  import { MAX_FILE_BYTES, MAX_ATTACHMENTS, MAX_MESSAGE_LENGTH } from "@pontia/cowork-contract/constants"
  import { observePromptWrap, promptLineClass } from '$lib/components/file-picker/promptLine'
  import { PREVIEW_TYPES } from '$lib/downloads/preview'
  import { useFileDrop, type FileDropTarget } from '../../components/chat/fileDrop.svelte'
  import AttachmentTile from '../../components/chat/AttachmentTile.svelte'
  import UploadOverlay from '../../components/chat/UploadOverlay.svelte'
  import AttachmentTray from '../../components/chat/AttachmentTray.svelte'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import PaperPlaneTiltIcon from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import { formatShortcutKeys } from '$lib/shortcuts/format'
  import { PromptInput, PromptInputSubmit } from '$lib/components/ai-elements/prompt-input'
  import { Kbd } from '$lib/components/ui/kbd'
  import { Badge } from '$lib/components/ui/badge'
  import * as Popover from '$lib/components/ui/popover'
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
    channelId,
    dmPeerId,
    teamId,
    label,
    members,
    onlineUserIds,
    mobile = false,
    refresh,
    submitLabel = "Send",
    allowEmpty = false,
    onSubmit,
  }: {
    channelId: string
    dmPeerId?: string | null
    teamId: string
    label: string
    mobile?: boolean
    onlineUserIds: string[]
    members: Members
    refresh?: (change?: import("./teamSession.svelte").FeedChange) => Promise<void>
    submitLabel?: string
    allowEmpty?: boolean
    onSubmit?: (input: import("./api").MessageInput) => Promise<void>
  } = $props()
  const access = useCowork()
  const key = new PluginKey('coworkMention')
  let anchor = $state<HTMLFormElement | null>(null)
  let element = $state<HTMLDivElement>()
  let multiline = $state(false)
  let picker: HTMLInputElement
  type Attachment = {
    id: number
    file: File
    thumbnailUrl?: string
    controller: AbortController
    fileId?: string
    progress: number
    error?: string
  }
  let attachments = $state.raw<Attachment[]>([])
  let nextId = 0

  function stageFile(file: File) {
    const item = $state<Attachment>({
      id: nextId++,
      file,
      controller: new AbortController(),
      progress: 0,
      thumbnailUrl: PREVIEW_TYPES.has(file.type) ? URL.createObjectURL(file) : undefined,
    })
    attachments = [...attachments, item]
    void upload(item)
  }

  async function upload(item: Attachment) {
    const { file } = item
    const team = teamId
    try {
      await access.coworkUpload(
        team, channelId, file, item.controller.signal,
        id => {
          item.fileId = id
          if (item.controller.signal.aborted) discard(team, id)
        },
        percent => { item.progress = percent },
      )
    } catch (cause) {
      if (!item.controller.signal.aborted) {
        item.error = String(cause)
        if (!isAbortError(cause)) toast.error(file.name + ': ' + item.error)
      }
    }
  }

  function addFiles(files: FileList | File[]) {
    for (const file of files) {
      if (attachments.length >= MAX_ATTACHMENTS) {
        toast.error('A message can have up to 10 attachments.')
        break
      }
      if (file.size > MAX_FILE_BYTES) {
        toast.error(file.name + ' exceeds 100 MiB.')
        continue
      }
      stageFile(file)
    }
  }

  function discard(team: string, id: string) {
    void access.api.discardFile(team, id)
      .catch(showCoworkError)
  }

  function retryUpload(item: Attachment) {
    if (item.fileId) discard(teamId, item.fileId)
    item.fileId = undefined
    item.error = undefined
    item.progress = 0
    void upload(item)
  }

  function removeFile(item: Attachment) {
    item.controller.abort()
    if (item.fileId) discard(teamId, item.fileId)
    if (item.thumbnailUrl) URL.revokeObjectURL(item.thumbnailUrl)
    attachments = attachments.filter(entry => entry !== item)
  }

  function clearSentFiles() {
    for (const item of attachments) if (item.thumbnailUrl) URL.revokeObjectURL(item.thumbnailUrl)
    attachments = []
  }

  function pasteFiles(event: ClipboardEvent) {
    const data = event.clipboardData
    if (busy || !data?.files.length || data.types.includes('text/rtf')) return
    event.preventDefault()
    event.stopPropagation()
    addFiles(data.files)
  }

  const fileDrop = useFileDrop()
  const dropTarget: FileDropTarget = {
    get element() { return anchor },
    get unavailableReason() { return busy ? 'A message is being sent. Add files after it finishes.' : null },
    add: addFiles,
  }
  $effect(() => fileDrop?.register(dropTarget))

  let editor: Editor
  let body = $state('')
  let selected = $state(0)
  let busy = $state(false)
  let suggestion = $state.raw<SuggestionProps | null>(null)
  const options = $derived(
    suggestion ? mentionCandidates(members, onlineUserIds, access.userId, suggestion.query, dmPeerId) : [],
  )
  const cannotSend = $derived(
    busy || body.length > MAX_MESSAGE_LENGTH || (!allowEmpty && !body.trim() && !attachments.length)
    || attachments.some(item => item.progress < 100 || item.error),
  )
  $effect(() => {
    if (!body) multiline = false
  })
  $effect(() => {
    if (!mobile && element && !multiline) return observePromptWrap(element, () => (multiline = true))
  })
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
        Placeholder.configure({ placeholder: 'Message ' + label }),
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
                  selected = (selected + (event.key === 'ArrowUp' ? -1 : 1) + options.length) % options.length
                else return false
                return true
              },
            }),
          },
        }),
      ],
      editorProps: {
        handleKeyDown: (_view, event) => {
          if (event.isComposing || event.key !== 'Enter' || !(event.ctrlKey || event.metaKey)) return false
          void send()
          return true
        },
        attributes: {
          role: 'textbox',
          'aria-label': 'Message ' + label,
          class: `${promptLineClass} ${mobile ? 'max-h-36' : 'max-h-48'} w-full overflow-y-auto whitespace-pre-wrap break-words outline-none`,
        },
      },
      onUpdate: ({ editor }) => (body = editor.getText({ blockSeparator: '\n' })),
    })
    return () => {
      if (!busy) attachments.forEach(removeFile)
      editor.destroy()
    }
  })
  async function send() {
    if (cannotSend) return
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
      let sentSeq: number | undefined
      const attachment_ids = attachments.map(item => item.fileId!)
      if (onSubmit) await onSubmit({ body, mentions, attachment_ids })
      else {
        const { seq, deliveries: results } = await sendChannelMessage(
          access, host, teamId, channelId, body, mentions, attachment_ids,
        )
        sentSeq = seq
        if (results.some((r) => !r.delivered && r.reason === 'offline'))
          toast.info('The device is offline. Send to the bot when it is back online.')
        if (results.some((r) => !r.delivered && r.reason === 'error'))
          toast.error('Delivery failed. Try again from the original message.')
      }
      clearSentFiles()
      if (editor.isDestroyed) return
      editor.commands.clearContent()
      await refresh?.({ full: false, changedMessages: [], throughSeq: sentSeq })
    } catch (e) {
      if (editor.isDestroyed) attachments.forEach(removeFile)
      showCoworkError(e)
    } finally {
      busy = false
      if (!editor.isDestroyed) editor.setEditable(true)
    }
  }
</script>

{#snippet addButton()}
  <Button
    type="button"
    variant="ghost"
    size={mobile ? 'icon-sm' : 'icon-circle-lg'}
    class={mobile ? 'mobile-icon mb-0.5 shrink-0' : undefined}
    aria-label="Add files"
    disabled={busy}
    onclick={() => picker.click()}
  >
    <PlusIcon class={mobile ? 'size-4' : 'size-5'} />
  </Button>
{/snippet}

<input bind:this={picker} type="file" multiple hidden aria-label="Select files" onchange={() => {
  if (picker.files && !busy) addFiles(picker.files)
  picker.value = ''
}} />
{#snippet tray()}
  {#if attachments.length}
    <AttachmentTray images={attachments.flatMap(item => item.thumbnailUrl ? [{ name: item.file.name, src: item.thumbnailUrl }] : [])}>
      {#snippet children(preview)}
        {#each attachments as item (item.id)}
          <AttachmentTile name={item.file.name} size={item.file.size} thumbnail={item.thumbnailUrl} onpreview={preview} failed={!!item.error} title={item.error} disabled={busy} onremove={() => removeFile(item)}>
            <UploadOverlay name={item.file.name} status={item.error ? 'failed' : item.progress < 100 ? 'uploading' : 'complete'}
              value={item.progress} disabled={busy} onretry={() => retryUpload(item)} />
          </AttachmentTile>
        {/each}
      {/snippet}
    </AttachmentTray>
  {/if}
{/snippet}
{#if mobile}{@render tray()}{/if}
<PromptInput
  onpastecapture={pasteFiles}
  bind:ref={anchor}
  onSubmit={send}
  class={mobile
    ? 'mobile-glass flex items-end p-1'
    : ['mx-auto w-full max-w-[760px]', fileDrop?.activeTarget === dropTarget && 'border-primary ring-3 ring-primary/20', !multiline && 'grid grid-cols-[auto_minmax(0,1fr)_auto] items-center']}
>
  {#if !mobile && attachments.length}<div class="col-span-3">{@render tray()}</div>{/if}
  <Popover.Root
    open={options.length > 0}
    onOpenChange={(open) => {
      if (!open && suggestion) exitSuggestion(editor.view, key)
    }}
  >
    <Popover.Content
      customAnchor={anchor}
      trapFocus={false}
      side="top"
      align="start"
      class="max-h-(--bits-popover-content-available-height) w-[min(22.5rem,calc(100vw-2rem))] overflow-y-auto p-2"
      onOpenAutoFocus={(e) => e.preventDefault()}
      onCloseAutoFocus={(e) => e.preventDefault()}
      onInteractOutside={(e) => {
        if (anchor?.contains(e.target as Node)) e.preventDefault()
      }}
    >
      <p class="px-2 text-xs text-muted-foreground">Members</p>
      <div role="listbox" aria-label="Members">
        {#each options as candidate, i (candidate.kind + candidate.id)}
          {@const query = suggestion?.query ?? ''}
          {@const match = candidate.name.toLowerCase().indexOf(query.toLowerCase())}
          <Button
            variant="ghost"
            role="option"
            aria-selected={i === selected}
            tabindex={-1}
            class={['w-full justify-start pointer-coarse:min-h-11', i === selected && 'bg-muted']}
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
            </span>{#if candidate.tag}<Badge variant="secondary">{candidate.tag}</Badge>{/if}
            {#if candidate.bot && candidate.online}<small class="ml-auto flex items-center gap-1">
                <span
                  class={[
                    'size-1.5 rounded-chip',
                    candidate.bot.work_status === 'processing' ? 'bg-busy' : 'bg-idle',
                  ]}
                ></span>
                {candidate.bot.work_status === 'processing' ? 'Processing' : 'Idle'}
              </small>
            {:else}<span
                aria-label={candidate.online ? 'Online' : 'Offline'}
                role="img"
                class={['ml-auto size-1.5 rounded-chip', candidate.online ? 'bg-idle' : 'bg-inactive']}
              ></span>{/if}
          </Button>{/each}
      </div>
      <small class="text-muted-foreground">
        <Kbd>↑</Kbd>
        <Kbd>↓</Kbd> to select · <Kbd>Enter</Kbd> to insert · <Kbd>Esc</Kbd> to close
      </small>
    </Popover.Content>
  </Popover.Root>
  {#if mobile}
    {@render addButton()}
  {:else if !multiline}
    <div class="py-1.5 pl-1.5">{@render addButton()}</div>
  {/if}
  <div
    bind:this={element}
    class={[
      mobile ? 'min-w-0 flex-1 [&_.ProseMirror]:px-1' : multiline ? '[&_.ProseMirror]:px-4' : 'min-w-0 [&_.ProseMirror]:pl-1.5',
      '[&_.is-editor-empty:first-child]:relative [&_.is-editor-empty:first-child]:before:pointer-events-none [&_.is-editor-empty:first-child]:before:absolute [&_.is-editor-empty:first-child]:before:inset-0 [&_.is-editor-empty:first-child]:before:truncate [&_.is-editor-empty:first-child]:before:text-muted-foreground [&_.is-editor-empty:first-child]:before:content-[attr(data-placeholder)]',
    ]}
  ></div>
  {#if mobile}
    <button
      type="submit"
      class="mobile-icon mb-0.5 bg-primary text-primary-foreground disabled:opacity-40"
      aria-label={submitLabel}
      aria-busy={busy}
      disabled={cannotSend}
      onmousedown={(event) => event.preventDefault()}
    >
      <PaperPlaneTiltIcon class="size-4" />
    </button>
  {:else}
    <div class={multiline ? 'flex items-center justify-between px-1.5 pb-1.5' : 'flex p-1.5'}>
      {#if multiline}{@render addButton()}{/if}
      <PromptInputSubmit
        pill
        {busy}
        disabled={cannotSend}
        label={submitLabel}
        tooltip={submitLabel}
        shortcut={formatShortcutKeys(['Mod', 'Enter'])}
      />
    </div>
  {/if}
</PromptInput>
