<script lang="ts">
  import { onMount } from 'svelte'
  import { goto } from '$app/navigation'
  import { page } from '$app/state'
  import { t } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { linkedPreview, panelTab, writePanel } from '$lib/sidePanelQuery'
  import type { LocalhostPreviewTarget } from '$lib/localhostPreview'
  import LocalhostPreviewPanel from '../../components/chat/LocalhostPreviewPanel.svelte'
  import TeamMessagesTab from '../../features/cowork/TeamMessagesTab.svelte'
  import { tryUseCowork } from '../../features/cowork/context'
  import { useDeviceRuntime } from '../../device/context'

  let { open, onmessage, botId }: {
    open: (tab: string, params: URLSearchParams) => void
    onmessage?: (id: string) => void
    botId?: string
  } = $props()
  const device = useDeviceRuntime()
  const stack = useMobileStack()!
  const cowork = tryUseCowork()
  let target = $state.raw<LocalhostPreviewTarget | null>(null)

  onMount(() => {
    const url = new URL(location.href)
    const params = new URLSearchParams(url.search)
    const tab = panelTab(params, !!botId)
    const message = onmessage && !params.has('topic') && params.get('message')
    writePanel(url, null)
    if (message) url.searchParams.delete('message')
    if (url.href === location.href) return
    let mounted = true
    void goto(url, { replaceState: true, state: page.state, keepFocus: true, noScroll: true }).then(() => {
      if (!mounted) return
      if (message) onmessage?.(message)
      if (tab === 'preview') {
        target = linkedPreview(params)
        stack.open({ title: $t('preview.title'), content: preview })
      } else if (tab === 'team' && cowork?.enabled) {
        stack.open({ title: $t('nav.teamMessages'), content: team })
      } else if (tab) open(tab, params)
    })
    return () => { mounted = false }
  })
</script>
{#snippet preview()}
  <div class="flex h-full flex-col">
    <LocalhostPreviewPanel bind:target access={device.access} />
  </div>
{/snippet}
{#snippet team()}<TeamMessagesTab currentDeviceId={device.id} currentBotId={botId} />{/snippet}
