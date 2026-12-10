<script lang="ts">
  import { showErrorToast } from '$lib/errorToast'
  import { createInputHistory } from '../../../features/chat/inputHistory'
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
  const history = $derived(createInputHistory(device.id, 'reply:' + message.id))
  let text = $state('')
  let deliveryError = $state('')
  let sending = $state(false)

  const quote = $derived(entryQuote(message)!)
  async function send() {
    if (sending || !text.trim()) return
    sending = true
    try {
      deliveryError = ''
      const result = await onsubmit(text.trim(), quote)
      if (result.status === 'failed') {
        deliveryError = result.failure?.summary ?? $t('bots.sendFailed')
        return
      }
      history.sent(text)
      text = ''
      open = false
    } catch (failure) {
      showErrorToast(failure)
    } finally {
      sending = false
    }
  }
</script>

<MobileBotSheet bind:open title={$t('bots.reply')}>
  <p class="rounded-item bg-muted px-3 py-1.5 text-sm leading-5"><span class="line-clamp-2">{quoteSummary(quote)}</span></p>
  <textarea
    {@attach (node) => node.focus()}
    bind:value={text}
    onblur={() => history.blur(text)}
    onkeydown={(event) => {
      const next = navigateReplyHistory(event, history)
      if (next !== undefined) text = next
    }}
    readonly={sending}
    aria-label={$t('bots.message')}
    class="my-2 w-full rounded-item border px-4 py-3 text-base"></textarea>
  {#if deliveryError}<p role="alert" class="text-xs text-destructive">{deliveryError}</p>{/if}
  <button
    class="min-h-11 rounded-chip bg-primary px-5 text-primary-foreground disabled:opacity-50"
    disabled={sending || !text.trim()}
    onclick={send}>{$t('common.send')}</button
  >
</MobileBotSheet>
