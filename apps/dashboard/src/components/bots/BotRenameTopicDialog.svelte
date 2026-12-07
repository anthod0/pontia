<script lang="ts">
  import { untrack } from 'svelte'
  import { Input } from '$lib/components/ui/input'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { t } from '$lib/i18n'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import type { BotTopicSummary } from '../../api/types'
  import { avatarColors } from './avatar'
  let { chat, topic }: { chat: BotChatController; topic: BotTopicSummary } = $props()
  let title = $state(untrack(() => topic.title))
  let input = $state<HTMLInputElement | null>(null)
  let busy = $state(false)
  const length = $derived(Array.from(title).length)
  const valid = $derived(!busy && title.trim() && title.trim() !== topic.title && length <= 60)
  async function submit(e: SubmitEvent) {
    e.preventDefault()
    if (!valid) return
    busy = true
    if (await chat.updateTopic(topic, { title: title.trim() })) chat.rename(null)
    busy = false
  }
</script>

<Dialog.Root
  open
  onOpenChange={(open) => {
    if (!open) chat.rename(null)
  }}
>
  <ResponsiveDialog
    mode="sheet"
    dismiss={() => chat.rename(null)}
    onOpenAutoFocus={(e) => {
      e.preventDefault()
      input?.focus()
      input?.select()
    }}
  >
    <Dialog.Title>{$t('botTopics.rename')}</Dialog.Title>
    <form class="grid gap-4 py-3" onsubmit={submit}>
      <label class="flex items-center gap-2">
        <strong style:color={avatarColors[topic.color]}>#</strong><Input
          bind:ref={input}
          bind:value={title}
          aria-label={$t('botTopics.title')}
          oninput={(e) => {
            title = Array.from(e.currentTarget.value).slice(0, 60).join('')
            e.currentTarget.value = title
          }}
        /><small class="tabular-nums text-muted-foreground">{length}/60</small>
      </label>
      <Dialog.Description>{$t('botTopics.renameHint')}</Dialog.Description>
      <Button type="submit" disabled={!valid}>{$t('common.save')}</Button>
    </form>
  </ResponsiveDialog>
</Dialog.Root>
