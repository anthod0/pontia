<script lang="ts">
  import { dashboardClient } from '../../clients'
  import type { Bot } from '../../api/types'
  import ClientIcon from '../chat/ClientIcon.svelte'
  let { bot, list = false }: { bot: Bot; list?: boolean } = $props()
</script>

<span class="flex min-w-0 items-center gap-1.5 whitespace-nowrap {list ? 'text-sm text-foreground' : 'text-xs text-muted-foreground'}">
  <ClientIcon clientType={bot.client_type} clientKey={bot.client_key} class={list ? 'size-4.5' : 'size-3.5'} />
  {dashboardClient(bot.client_type)?.displayName(bot.client_key) ?? bot.client_type} ·
  <span class="truncate font-mono">{bot.model}</span>
  {#if bot.reasoning_effort}
    · {bot.reasoning_effort}{/if}
</span>
