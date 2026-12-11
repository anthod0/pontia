<script lang="ts">
  import { showCoworkError } from './errorToast'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Label } from '$lib/components/ui/label'
  import { Input } from '$lib/components/ui/input'
  import { useDashboardHost } from '../../device/hostContext'
  import { useCowork } from './context'
  import Composer from './Composer.svelte'
  import type { Team, ChannelSummary, TeamSnapshot } from './types'
  import type { MessageInput } from './api'

  let {team, channel, snapshot}: {team: Team; channel: ChannelSummary; snapshot: TeamSnapshot} = $props()
  const access = useCowork(), host = useDashboardHost()
  let name = $state('')
  let busy = $state(false)
  const from = $derived(page.url.searchParams.get('from'))
  const parentPath = $derived('/teams/' + team.slug + '/c/' + channel.id)
  async function create(input: MessageInput | {parent_message_id: string}) {
    if (!name.trim()) throw new Error('Enter a topic title.')
    const result = await access.api.createTopic(team.id, channel.id, {name:name.trim(), ...input})
    if ('body' in input && !input.attachment_ids?.length) {
      for (const req of result.self_trigger_requests ?? []) {
        const delivery = await access.deliverSelfTrigger(host, team.id, req).catch(() => ({delivered:false}))
        if (!delivery.delivered) toast.info('Send to the bot from the opening post.')
      }
    }
    await goto(parentPath + '/t/' + result.topic.id)
  }
  async function createLinked(event: SubmitEvent) {
    event.preventDefault()
    if (!from || busy) return
    busy = true
    try { await create({ parent_message_id: from }) }
    catch (cause) { showCoworkError(cause) }
    finally { busy = false }
  }
</script>

<main class="flex min-w-0 flex-1 flex-col bg-surface">
  <header class="flex h-14 shrink-0 items-center gap-3 border-b bg-card px-5">
    <Button variant="ghost" size="sm" href={parentPath + (from ? '#message-' + from : '')}>Back</Button>
    <h1 class="font-semibold">{channel.name} / New topic</h1>
  </header>
  <div class="mx-auto grid w-full max-w-3xl gap-4 p-5">
    <form class="grid gap-2" onsubmit={createLinked}>
      <Label for="topic-title">Topic title</Label>
      <Input id="topic-title" bind:value={name} required maxlength={100} />
      {#if from}<Button type="submit" disabled={busy || !name.trim()}>Create topic</Button>{/if}
    </form>
    {#if !from}<Composer mobile={isMobileShell()} channelId={channel.kind === 'forum' ? snapshot.channels.find(c => c.is_default)!.id : channel.id}
      teamId={team.id} members={snapshot} onlineUserIds={snapshot.online_user_ids} label="opening post" submitLabel="Create topic" onSubmit={create}/>{/if}
  </div>
</main>
