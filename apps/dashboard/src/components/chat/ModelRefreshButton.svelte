<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import { Button } from '$lib/components/ui/button'
  import { showErrorToast } from '$lib/errorToast'
  import { t } from '$lib/i18n'
  import type { AgentClientView } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { modelCatalogRefresh } from '../../queries/modelCatalog'

  let { client, workspaceId, mobile = false }: {
    client: Pick<AgentClientView, 'client_type' | 'client_key'>
    workspaceId?: string
    mobile?: boolean
  } = $props()

  const device = useDeviceRuntime()
  const refresh = createQuery(
    () => modelCatalogRefresh(device, client, workspaceId),
    () => device.queryClient,
  )

  async function reload() {
    const result = await refresh.refetch({ cancelRefetch: false })
    if (result.isError) showErrorToast($t('model.refreshFailed'))
  }
</script>

<Button
  type="button"
  variant="ghost"
  size="icon"
  class={mobile ? 'size-11 shrink-0 text-muted-foreground [&_svg]:size-5' : 'size-7 shrink-0'}
  title={$t('model.refresh')}
  aria-label={$t('model.refresh')}
  disabled={refresh.isFetching}
  onclick={reload}
>
  <ArrowClockwiseIcon class={refresh.isFetching ? 'animate-spin' : undefined} />
</Button>
