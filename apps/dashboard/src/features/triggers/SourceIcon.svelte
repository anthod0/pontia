<script lang="ts">
  import CatalogIcon from '$lib/components/catalog/CatalogIcon.svelte'
  import Hook from 'phosphor-svelte/lib/WebhooksLogoIcon'
  import XLogo from 'phosphor-svelte/lib/XLogoIcon'
  import Rss from 'phosphor-svelte/lib/RssIcon'
  import Folder from 'phosphor-svelte/lib/FolderIcon'
  import Gauge from 'phosphor-svelte/lib/GaugeIcon'
  import type { Kind } from './catalog'
  let { kind, small=false }: { kind: Kind;small?:boolean } = $props()
  const icons = { webhook: Hook, system_load: Gauge, rss: Rss, path_watch: Folder, x_stream: XLogo } satisfies Record<
    Exclude<Kind, 'github' | 'sentry' | 'stripe' | 'linear' | 'paddle' | 'shopify'>,
    typeof Hook
  >
</script>

{#if kind === 'github' || kind === 'sentry'}<CatalogIcon name={kind} icon="mono" />
{:else if kind === 'stripe' || kind === 'linear' || kind === 'paddle' || kind === 'shopify'}
  <CatalogIcon name={kind} icon="color" />
{:else}
  {@const Icon = icons[kind]}
  {#if small}<Icon size={16}/>{:else if kind === 'x_stream'}<Icon size={32} />{:else}
    <span class="grid size-8 shrink-0 place-items-center rounded-item bg-muted"><Icon size={20} /></span>
  {/if}
{/if}
