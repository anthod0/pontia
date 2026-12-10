<script lang="ts">
  import FailureNotice from '$lib/components/FailureNotice.svelte'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { clientDisplayName } from '../../clients'
  import { useDeviceRuntime } from '../../device/context'
  import type { AgentClientAuthStatus, AgentClientView, BotNotice } from '../../api/types'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import AgentClientLoginDialog from '../settings/AgentClientLoginDialog.svelte'
  import BotSettingsDialog from './BotSettingsDialog.svelte'

  let { chat, notices }: { chat: BotChatController; notices: BotNotice[] } = $props()
  const entry = $derived(notices[notices.length - 1])
  const earlier = $derived(notices.slice(0, -1).map(n => ({
    ...n.failure, session_id: n.session_id, turn_id: n.turn_id, event_type: n.kind, time: n.created_at,
  })))
  const device = useDeviceRuntime()
  const bot = $derived(chat.timeline.bot)
  let settingsOpen = $state(false)
  let login = $state<{ client: AgentClientView; auth: AgentClientAuthStatus } | null>(null)
  let loginOpen = $state(false)

  async function openLogin() {
    if (!bot) return
    const topic = chat.view.topic
    const { client_type, client_key } = bot
    const client = (await device.api.listAgentClients()).find(c => c.client_type === client_type && c.client_key === client_key)
    const auth = client?.auth_supported ? await device.api.getAgentClientAuth(client) : null
    if (chat.timeline.signal.aborted || chat.view.topic !== topic) return
    if (client && auth?.methods.length) {
      login = { client, auth }
      loginOpen = true
    } else {
      await navigate('/settings/clients', { client: client_type + ':' + client_key })
    }
  }
</script>

<FailureNotice {earlier} clientType={bot?.client_type} clientKey={bot?.client_key} failure={entry.failure} sessionId={entry.session_id} turnId={entry.turn_id ?? undefined}
  eventType={entry.kind} time={entry.created_at} client={bot ? clientDisplayName(bot.client_type) : undefined}
  onretry={chat.canRetryNotice(entry) ? () => chat.retryNotice(entry) : undefined} onlogin={openLogin} onmodel={() => settingsOpen = true} modelActionLabel={$t('model.choose')}
  onopensession={entry.session_id ? () => navigate('/chat/' + encodeURIComponent(entry.session_id!)) : undefined} />
{#if settingsOpen && bot}
  <BotSettingsDialog {bot} onclose={() => settingsOpen = false} onsaved={() => { settingsOpen = false; chat.timeline.refresh(true) }} />
{/if}
{#if login}
  <AgentClientLoginDialog bind:open={loginOpen} client={login.client} auth={login.auth} onSignedIn={() => loginOpen = false} />
{/if}
