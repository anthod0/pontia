<script lang="ts">
  import { t } from '$lib/i18n'

  let { settingsUrl, compact = false }: { settingsUrl: string; compact?: boolean } = $props()
  const href = $derived(settingsUrl.replace(/(\/settings\/apps\/[^/?#]+)\/?$/, '$1/advanced'))
</script>

{#if !compact}{$t('github.manualDelete')}{/if}
<a class="text-primary underline" {href} target="_blank" rel="noopener noreferrer">
  {$t(compact ? 'github.deleteOnGithub' : 'github.advanced')} ↗
</a>
