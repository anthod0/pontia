<script lang="ts">
  import type { Snippet } from 'svelte'
  import { navigate } from '$lib/navigation'
  import { useDeviceRuntime } from '../../device/context'
  import type { AgentClientAuthStatus, AgentClientView } from '../../api/types'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import AgentClientLoginDialog from '../settings/AgentClientLoginDialog.svelte'
  import BotSettingsDialog from './BotSettingsDialog.svelte'

  let {chat,children}: {chat:BotChatController; children:Snippet<[()=>Promise<void>,()=>void]>}=$props()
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

{@render children(openLogin, () => settingsOpen = true)}
{#if settingsOpen && bot}
  <BotSettingsDialog {bot} onclose={() => settingsOpen = false} onsaved={() => { settingsOpen = false; chat.timeline.refresh(true) }} />
{/if}
{#if login}
  <AgentClientLoginDialog bind:open={loginOpen} client={login.client} auth={login.auth} onSignedIn={() => loginOpen = false} />
{/if}
