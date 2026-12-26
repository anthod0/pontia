<script lang="ts">
  import { dashboardClient } from '../../clients'
  import type { Bot } from '../../api/types'
  import ClientIcon from '../chat/ClientIcon.svelte'
  let { bot }: { bot: Bot } = $props()
</script>

<span class="flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground whitespace-nowrap">
  <ClientIcon clientType={bot.client_type} clientKey={bot.client_key} class="size-3.5 shrink-0" />
  {dashboardClient(bot.client_type)?.displayName(bot.client_key) ?? bot.client_type} ·
  <span class="truncate font-mono">{bot.model}</span>
  {#if bot.reasoning_effort}
    · {bot.reasoning_effort}{/if}
</span>
