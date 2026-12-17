<script lang="ts">
  import CatalogIcon from '$lib/components/catalog/CatalogIcon.svelte'
  import Card from 'phosphor-svelte/lib/CreditCardIcon'
  import Hook from 'phosphor-svelte/lib/WebhooksLogoIcon'
  import XLogo from 'phosphor-svelte/lib/XLogoIcon'
  import Gauge from 'phosphor-svelte/lib/GaugeIcon'
  import type { Kind } from './catalog'
  let { kind, small=false }: { kind: Kind;small?:boolean } = $props()
  const icons = { webhook: Hook, paddle: Card, system_load: Gauge, x_stream: XLogo } satisfies Record<
    Exclude<Kind, 'github' | 'stripe' | 'linear'>,
    typeof Hook
  >
</script>

{#if kind === 'github'}<CatalogIcon name="github" icon="mono" />
{:else if kind === 'stripe'}<CatalogIcon name="stripe" icon="color" />
{:else if kind === 'linear'}<CatalogIcon name="linear" icon="color" />
{:else}
  {@const Icon = icons[kind]}
  {#if small}<Icon size={16}/>{:else if kind === 'x_stream'}<Icon size={32} />{:else}
    <span class="grid size-8 shrink-0 place-items-center rounded-item bg-muted"><Icon size={20} /></span>
  {/if}
{/if}
