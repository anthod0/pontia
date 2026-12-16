<script lang="ts">
  import { onDestroy } from 'svelte'
  import * as PromptInput from '$lib/components/ai-elements/prompt-input'
  import { entryQuote, type BotQuote } from '$lib/botQuote'
  import { showErrorToast } from '$lib/errorToast'
  import { t } from '$lib/i18n'
  import type { BotMessage } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { ReplyDraft } from '../../features/chat/replyDraft.svelte'
  import ReplySecrets from '../chat/ReplySecrets.svelte'

  let { message, delivery }: {
    message: BotMessage
    delivery: { reply: (quote: BotQuote, text: string, retry: () => boolean) => Promise<boolean> }
      | { post: (text: string, quote: BotQuote) => Promise<BotMessage> }
  } = $props()
  const device = useDeviceRuntime()
  const messageId = $derived(message.id)
  let draft = $derived(new ReplyDraft(device.id, messageId))
  let error = $state('')
  let mounted = true
  onDestroy(() => { mounted = false })

  function reset() {
    error = ''
    draft = new ReplyDraft(device.id, message.id)
  }

  function submit(current: ReplyDraft) {
    if (!mounted || current !== draft) return false
    const text = current.prepareSend()
    if (!text) return false
    void send(current, text)
    return true
  }

  async function send(current: ReplyDraft, text: string) {
    const quote = entryQuote(message)!
    error = ''
    try {
      if ('post' in delivery) {
        const result = await delivery.post(text.trim(), quote)
        if (result.status === 'failed') {
          error = result.failure?.summary ?? $t('bots.sendFailed')
          return
        }
      } else if (!await delivery.reply(quote, text, () => submit(current))) return
      current.history.sent(current.value)
      reset()
    } catch (failure) {
      showErrorToast(failure)
    } finally {
      current.sending = false
    }
  }
</script>

<PromptInput.Root class="min-w-0 flex-1 rounded-field" aria-label={$t('bots.reply')} onSubmit={() => submit(draft)}>
  <ReplySecrets {draft} />
  <div class="flex items-start">
    <PromptInput.Textarea rows={1} {@attach (node: HTMLTextAreaElement) => { draft.input = node }} bind:value={draft.value}
      placeholder={$t('bots.reply')} aria-label={$t('bots.reply')} readonly={draft.sending}
      oninput={draft.oninput} onblur={draft.onblur}
      onkeydown={event => draft.keydown(event, () => { draft.input?.blur(); reset() }, 'reply' in delivery ? () => submit(draft) : undefined)}
      class="min-h-0 max-h-32 min-w-0 flex-1 px-2.5 py-[5px] text-13 leading-5 touch-target:py-[11px] touch-target:text-base" />
    {#if draft.value.trim()}
      <PromptInput.Submit busy={draft.sending} labelClass="sr-only" class="m-[3px] size-6 rounded-full p-0 touch-target:size-9" />
    {/if}
  </div>
  {#if error}<p role="alert" class="px-2 pb-1 text-xs text-destructive">{error}</p>{/if}
</PromptInput.Root>
