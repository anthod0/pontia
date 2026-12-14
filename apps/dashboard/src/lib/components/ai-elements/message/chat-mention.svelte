<script lang="ts">
  import RobotIcon from 'phosphor-svelte/lib/RobotIcon'
  import HashIcon from 'phosphor-svelte/lib/HashIcon'
  import type { ChatMention } from '$lib/chatMention'

  let { kind, name }: ChatMention = $props()
</script>

<span data-mention={kind} class="rounded-tooltip bg-primary/10 px-1 py-0.5 font-medium text-primary [overflow-wrap:anywhere]">{#if kind === 'bot'}<RobotIcon class="mr-1 inline size-3.5 align-[-0.125em]" />{:else}<HashIcon class="mr-1 inline size-3.5 align-[-0.125em]" />{/if}@{name}</span>
