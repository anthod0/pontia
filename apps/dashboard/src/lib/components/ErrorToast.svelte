<script lang="ts">
  import { isAbortError } from '../../api/errors'
  import { untrack } from 'svelte'
  import { showErrorToast } from '$lib/errorToast'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'

  let { message, retry }: { message: string | Error | null | undefined; retry?: () => void } = $props()
  $effect(() => {
    const error = message
    untrack(() => showErrorToast(error))
  })
</script>

{#if retry && !isAbortError(message)}<Button variant="outline" size="sm" type="button" onclick={retry}>{$t('common.retry')}</Button>{/if}
