<script lang="ts">
  import { showCoworkError } from '../errorToast'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Label } from '$lib/components/ui/label'
  import { Input } from '$lib/components/ui/input'
  import { useDashboardHost } from '../../../device/hostContext'
  import { useCowork } from '../context'
  import Composer from '../Composer.svelte'
  import type { Team, ChannelSummary, TopicSummary, TeamSnapshot } from '../types'
  import type { MessageInput } from '../api'

  let { team, channel, snapshot, source, created }: {
    team: Team
    channel: ChannelSummary
    snapshot: TeamSnapshot
    source?: string
    created: (topic: TopicSummary) => void
  } = $props()
  const access = useCowork()
  const host = useDashboardHost()
  let name = $state('')
  let busy = $state(false)
  async function create(input: MessageInput | { parent_message_id: string }) {
    if (!name.trim()) throw new Error('Enter a topic title.')
    const result = await access.api.createTopic(team.id, channel.id, { name: name.trim(), ...input })
    if ('body' in input && !input.attachment_ids?.length) {
      for (const req of result.self_trigger_requests ?? []) {
        const delivery = await access.deliverSelfTrigger(host, team.id, req).catch(() => ({ delivered: false }))
        if (!delivery.delivered) toast.info('Send to the bot from the opening post.')
      }
    }
    created(result.topic)
  }
  async function createLinked(event: SubmitEvent) {
    event.preventDefault()
    if (!source || busy) return
    busy = true
    try { await create({ parent_message_id: source }) }
    catch (cause) { showCoworkError(cause) }
    finally { busy = false }
  }
</script>

<div class="grid gap-4 py-2">
  <form class="grid gap-2" onsubmit={createLinked}>
    <Label for="topic-title">Topic title</Label>
    <Input id="topic-title" bind:value={name} required maxlength={100} />
    {#if source}<Button type="submit" disabled={busy || !name.trim()}>Create topic</Button>{/if}
  </form>
  {#if !source}
    <Composer
      mobile
      channelId={channel.kind === 'forum' ? snapshot.channels.find(c => c.is_default)!.id : channel.id}
      teamId={team.id}
      members={snapshot}
      onlineUserIds={snapshot.online_user_ids}
      label="opening post"
      submitLabel="Create topic"
      onSubmit={create}
    />
  {/if}
</div>
