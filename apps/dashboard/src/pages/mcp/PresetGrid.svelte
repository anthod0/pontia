<script lang="ts">
  import { isConnected } from './model'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import type { McpServerInput, McpServerView } from '../../api/types'
  import cloudflare from '../../assets/mcp-icons/cloudflare.svg?raw'
  import github from '../../assets/mcp-icons/github.svg?raw'
  import notion from '../../assets/mcp-icons/notion.svg?raw'
  import linear from '../../assets/mcp-icons/linear.svg?raw'
  import sentry from '../../assets/mcp-icons/sentry.svg?raw'
  import stripe from '../../assets/mcp-icons/stripe.svg?raw'
  import atlassian from '../../assets/mcp-icons/atlassian.svg?raw'
  import neon from '../../assets/mcp-icons/neon.svg?raw'
  import posthog from '../../assets/mcp-icons/posthog.svg?raw'
  import { findServer, presetInput, presets } from './presets'

  let { servers, busy, connect, edit }: {
    servers: McpServerView[]
    busy: boolean
    connect: (target: McpServerInput | string) => void
    edit: (server: McpServerView) => void
  } = $props()

  const id = $props.id()
  const icons = { cloudflare, notion, github, linear, sentry, stripe, atlassian, neon, posthog }
</script>

<h3 class="mb-2 text-sm font-medium">{$t('mcp.quickConnect')}</h3>
<div class="mb-6 grid grid-cols-[repeat(auto-fit,minmax(min(100%,17rem),1fr))] gap-3">
  {#each presets as preset (preset.name)}
    {@const server = findServer(preset, servers)}
    {@const status = server?.oauth?.status}
    {@const connected = isConnected(status)}
    {@const prefix = id + '-' + preset.name}
    {@const icon = icons[preset.name].replace(/\bid="([^"]+)"/g, `id="${prefix}-$1"`).replace(/url\(#([^)]+)\)/g, `url(#${prefix}-$1)`)}
    <div class="flex flex-wrap items-center gap-2 rounded-panel border bg-card p-3">
      <span aria-hidden="true" class="size-8 [&>svg]:size-full">{@html icon}</span>
      <div class="grid flex-1 gap-1">
        <span class="text-sm font-medium">{preset.title}</span>
        {#if connected}
          <Badge variant="secondary">{$t('mcp.presetConnected')}</Badge>
        {:else}
          <span class="text-xs text-muted-foreground">{new URL(preset.url).hostname}</span>
        {/if}
      </div>
      {#if server && connected}
        <Button variant="outline" size="sm" disabled={busy} onclick={() => edit(server)}>{$t('mcp.manage')}</Button>
      {:else}
        <Button variant="outline" size="sm" disabled={busy} onclick={() => connect(server?.id ?? presetInput(preset, servers))}>
          {$t(!server ? 'mcp.connect' : !status || status === 'unauthenticated' ? 'mcp.finishLogin' : 'mcp.reconnect')}
        </Button>
      {/if}
      <span class="w-full text-xs text-muted-foreground">{$t(`mcp.preset.${preset.name}`)}</span>
    </div>
  {/each}
</div>
