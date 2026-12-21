<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'

  let { busy, login }: { busy: boolean, login: (loopback: boolean) => void } = $props()
</script>

<div class="flex flex-wrap items-center gap-2">
  <Button size="sm" disabled={busy} onclick={() => login(true)}>{$t('mcp.pasteLogin')}</Button>
  <Button size="sm" variant="outline" disabled={busy} onclick={() => login(false)}>{$t('mcp.autoLogin')}</Button>
</div>
