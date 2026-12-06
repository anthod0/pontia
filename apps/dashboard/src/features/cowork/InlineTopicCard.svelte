<script lang="ts">
  import MessageTime from '$lib/components/MessageTime.svelte'
  import type { TopicSummary, Members } from './types'
  let { topic, members, href }: { topic: TopicSummary; members: Members; href: string } = $props()
  const reply = $derived(topic.latest_reply)
  const sender = $derived(reply?.sender_team_bot_id
    ? members.bots.find(b => b.id === reply?.sender_team_bot_id)?.name ?? 'Bot'
    : members.members.find(m => m.user_id === reply?.sender_user_id)?.display_name ?? 'Member')
</script>

<a {href} class="mt-2 grid max-w-md gap-1 rounded-item border bg-card px-3 py-2 hover:border-primary group-target/message:border-primary group-target/message:bg-primary/10">
  <strong class="truncate">{topic.name}</strong>
  <span class="flex gap-2 text-xs text-muted-foreground">
    {#if reply}<span class="truncate">{sender} · {reply.body || 'Attachment'}</span><MessageTime value={reply.created_at} class="ml-auto shrink-0" />
    {:else}No replies yet{/if}
  </span>
</a>
