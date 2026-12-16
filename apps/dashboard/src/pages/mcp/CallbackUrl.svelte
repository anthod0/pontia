<script lang="ts">
  import { t } from '$lib/i18n'
  import { Input } from '$lib/components/ui/input'
  import { Button } from '$lib/components/ui/button'
  import { toast } from 'svelte-sonner'
  import { copyText } from '$lib/copyText'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import { callbackUrl } from './oauth'
</script>

<div class="grid min-w-0 gap-1.5 text-sm font-medium">{$t('mcp.callbackUrl')}
  <div class="flex items-center gap-1">
    <Input readonly aria-label={$t('mcp.callbackUrl')} class="font-mono text-xs" value={callbackUrl()} />
    <Button variant="ghost" size="icon" aria-label={$t('common.copy')} onclick={async () => {
      if (await copyText(callbackUrl())) toast.success($t('common.copied'))
      else toast.error($t('secrets.copyFailed'))
    }}><CopyIcon /></Button>
  </div>
</div>
