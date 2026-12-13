<script lang="ts">
  import FailureNotice from '$lib/components/FailureNotice.svelte'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { clientDisplayName } from '../../clients'
  import type { BotNotice } from '../../api/types'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import BotRecovery from './BotRecovery.svelte'
  let { chat, notices }: { chat: BotChatController; notices: BotNotice[] } = $props()
  const entry = $derived(notices[notices.length - 1])
  const earlier = $derived(notices.slice(0, -1).map(n => ({
    ...n.failure, session_id: n.session_id, turn_id: n.turn_id, event_type: n.kind, time: n.created_at,
  })))
  const bot = $derived(chat.timeline.bot)
</script>

<BotRecovery {chat}>
{#snippet children(openLogin,openModel)}
<FailureNotice {earlier} clientType={bot?.client_type} clientKey={bot?.client_key} failure={entry.failure} sessionId={entry.session_id} turnId={entry.turn_id ?? undefined}
  eventType={entry.kind} time={entry.created_at} client={bot ? clientDisplayName(bot.client_type) : undefined}
  onretry={chat.canRetryNotice(entry) ? () => chat.retryNotice(entry) : undefined} onlogin={openLogin} onmodel={openModel} modelActionLabel={$t('model.choose')}
  onopensession={entry.session_id ? () => navigate('/chat/' + encodeURIComponent(entry.session_id!)) : undefined} />
{/snippet}
</BotRecovery>
