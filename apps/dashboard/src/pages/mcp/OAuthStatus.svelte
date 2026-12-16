<script lang="ts">
  import { isConnected } from './model'
  import { t } from '$lib/i18n'
  import { Badge } from '$lib/components/ui/badge'
  import type { McpOAuthView } from '../../api/types'
  let { oauth }: { oauth?: McpOAuthView | null } = $props()
  const status = $derived(oauth?.status ?? 'unauthenticated')
  const connected = $derived(isConnected(status))
</script>

<span class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
  <Badge variant="secondary" class={connected ? 'text-primary' : 'text-warning-foreground'}>
    OAuth · {$t(status === 'expiring' ? 'mcp.connected' : `mcp.${status}`)}
  </Badge>
  {#if oauth?.has_refresh_token}{$t('mcp.refresh')}{/if}
</span>
