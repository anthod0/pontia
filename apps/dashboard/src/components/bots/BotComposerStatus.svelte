<script lang="ts">
  import type { Bot, BotWorkStatus } from '../../api/types'
  import { t } from '$lib/i18n'
  import { botWorkStatusLabel } from '$lib/i18n/status'
  import BotAvatar from './BotAvatar.svelte'

  let { bot, status, mobile = false }: { bot: Bot, status: BotWorkStatus, mobile?: boolean } = $props()
</script>

{#if status.kind !== 'idle'}
  <p class={['flex min-w-0 gap-2 text-sm leading-5 text-muted-foreground', mobile ? 'items-center px-3 py-1' : 'mb-2 items-start px-2']} role="status">
    <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} working class="size-5 shrink-0" />
    <span class={['shimmer min-w-0', mobile ? 'truncate' : 'line-clamp-2 [overflow-wrap:anywhere]']} style:--_highlight={mobile ? 'var(--foreground)' : undefined} title={status.kind === 'working' ? status.title : undefined}>{botWorkStatusLabel(status, $t)}</span>
  </p>
{/if}
