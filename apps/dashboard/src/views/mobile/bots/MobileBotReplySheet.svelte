<script lang="ts">
  import { showErrorToast } from '$lib/errorToast'
  import { ReplyDraft } from '../../../features/chat/replyDraft.svelte'
  import ReplySecrets from '../../../components/chat/ReplySecrets.svelte'
  import { navigateReplyHistory } from '../../../features/chat/replyInputHistory'
  import { useDeviceRuntime } from '../../../device/context'
  import { t } from '$lib/i18n'
  import { entryQuote, quoteSummary, type BotQuote } from '$lib/botQuote'
  import type { BotMessage } from '../../../api/types'
  import MobileBotSheet from './MobileBotSheet.svelte'
  let {
    open = $bindable(false),
    message,
    onsubmit,
  }: { open: boolean; message: BotMessage; onsubmit: (text: string, quote: BotQuote) => Promise<BotMessage> } = $props()
  const device = useDeviceRuntime()
  const draft = $derived(new ReplyDraft(device.id, message.id))
  let deliveryError = $state('')

  const quote = $derived(entryQuote(message)!)
  async function send() {
    const text = draft.prepareSend()
    if (!text) return
    try {
      deliveryError = ''
      const result = await onsubmit(text.trim(), quote)
      if (result.status === 'failed') {
        deliveryError = result.failure?.summary ?? $t('bots.sendFailed')
        return
      }
      draft.history.sent(draft.value)
      draft.value = ''
      open = false
    } catch (failure) {
      showErrorToast(failure)
    } finally {
      draft.sending = false
    }
  }
</script>

<MobileBotSheet bind:open title={$t('bots.reply')}>
  <p class="rounded-item bg-muted px-3 py-1.5 text-sm leading-5"><span class="line-clamp-2">{quoteSummary(quote)}</span></p>
  <ReplySecrets {draft} />
  <textarea
    bind:this={draft.input}
    {@attach (node) => node.focus()}
    bind:value={draft.value}
    oninput={draft.oninput}
    onblur={draft.onblur}
    onkeydown={(event) => {
      const next = navigateReplyHistory(event, draft.history)
      if (next !== undefined) draft.value = next
    }}
    readonly={draft.sending}
    aria-label={$t('bots.message')}
    class="my-2 w-full rounded-item border px-4 py-3 text-base"></textarea>
  {#if deliveryError}<p role="alert" class="text-xs text-destructive">{deliveryError}</p>{/if}
  <button
    class="min-h-11 rounded-chip bg-primary px-5 text-primary-foreground disabled:opacity-50"
    disabled={draft.sending || !draft.value.trim()}
    onclick={send}>{$t('common.send')}</button
  >
</MobileBotSheet>
