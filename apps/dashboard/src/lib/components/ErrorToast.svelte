<script lang="ts">
  import { untrack } from 'svelte'
  import { showErrorToast } from '$lib/errorToast'
  import { useTranslator } from '$lib/i18n/context'
  import { Button } from '$lib/components/ui/button'

  let { message, retry }: { message: string | null | undefined; retry?: () => void } = $props()
  const t = useTranslator()
  $effect(() => {
    const error = message
    untrack(() => showErrorToast(error))
  })
</script>

{#if retry}<Button variant="outline" size="sm" type="button" onclick={retry}>{$t('common.retry')}</Button>{/if}
