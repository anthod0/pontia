<script lang="ts">
  import FileAttachment from './FileAttachment.svelte'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import type { Members, ChannelMessage } from './types'
  let {
    teamId,
    message,
    members,
    myId,
  }: { teamId: string; message: ChannelMessage<string | null>; members: Members; myId: string | null } = $props()
  const parts = $derived.by(() => {
    const mentions = message.mentions.map((m) => {
      const bot = m.target_kind === 'team_bot' ? members.bots.find((b) => b.id === m.target_id) : null
      const human = m.target_kind === 'user' ? members.members.find((u) => u.user_id === m.target_id) : null
      return {
        name: '@' + (bot?.name ?? human?.display_name ?? m.target_id),
        bot,
        mine: human?.user_id === myId,
      }
    })
    const names = mentions.map((m) => m.name).sort((a, b) => b.length - a.length)
    if (!names.length) return [{ text: message.body, mention: undefined }]
    const pattern = names.map((n) => n.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')
    const remaining = [...mentions]
    return message.body.split(new RegExp('(' + pattern + ')', 'g')).map((text, i) => {
      const match = i % 2 ? remaining.findIndex((m) => m.name === text) : -1
      return { text, mention: match < 0 ? undefined : remaining.splice(match, 1)[0] }
    })
  })
</script>

{#if message.deleted_at}<p class="text-muted-foreground">This message was deleted.</p>
{:else}<p class="whitespace-pre-wrap break-words leading-relaxed">
    {#each parts as part}{#if part.mention}<span
          class={[
            'inline-flex items-center gap-1 rounded-chip px-1',
            part.mention.mine ? 'bg-warning/10 text-warning' : 'bg-primary/10 text-primary',
          ]}
        >
          {#if part.mention.bot}<BotAvatar
              shape={part.mention.bot.avatar_shape ?? 'classic'}
              color={part.mention.bot.avatar_color ?? 'aqua'}
              class="size-3.5"
            />{/if}{part.text}
        </span>{:else}{part.text}{/if}{/each}{#if message.edited_at || (message.edit_version ?? 1) > 1}<small
        class="ml-2 text-muted-foreground"
      >
        (Edited)
      </small>{/if}
  </p>
  {#each message.attachments ?? [] as file (file.id)}
    <FileAttachment {file} {teamId} />
  {/each}
{/if}
