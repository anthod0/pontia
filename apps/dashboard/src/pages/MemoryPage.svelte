<script lang="ts">
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { t } from '$lib/i18n'
  import MemoryBrowser from './memory/MemoryBrowser.svelte'
</script>

<section class="space-y-4">
  {#if !isMobileShell()}<p class="text-sm text-muted-foreground">{$t('memory.description')}</p>{/if}
  <MemoryBrowser />
</section>
