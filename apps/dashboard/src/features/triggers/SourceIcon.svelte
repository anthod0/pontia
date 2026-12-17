<script lang="ts">
  import CatalogIcon from '$lib/components/catalog/CatalogIcon.svelte'
  import Hook from 'phosphor-svelte/lib/WebhooksLogoIcon'
  import Gauge from 'phosphor-svelte/lib/GaugeIcon'
  import type { Kind } from './catalog'
  let { kind }: { kind: Kind } = $props()
</script>

{#if kind === 'github'}<CatalogIcon name="github" icon="mono" />
{:else}<span class="grid size-8 shrink-0 place-items-center rounded-item bg-muted">
    {#if kind === 'webhook'}<Hook size={20} />{:else}<Gauge size={20} />{/if}
  </span>{/if}
