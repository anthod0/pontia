<script lang="ts">
  import ChangelogLink from '../../components/settings/ChangelogLink.svelte'
  import { suppressStarPrompt } from '$lib/githubStar.svelte'
  import { untrack } from 'svelte'
  import { toast } from 'svelte-sonner'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import { t } from '$lib/i18n'
  import { copyText } from '$lib/copyText'
  import { dashboardVersion, versionNotice } from './deviceVersion'
  import type { DeviceUpdate } from './deviceUpdate.svelte'

  let { update, online }: { update: DeviceUpdate; online: boolean } = $props()
  const ignored = $derived(update.ignored.current)
  const notice = $derived(versionNotice(update.version))
  const actionable = $derived(online && update.canUpdate)
  $effect(() => {
    const translate = $t
    const progress = update.pendingTarget
    const phase = update.phase
    const result = update.result
    const available = actionable
    const kind = notice
    const visible = online && kind && !update.confirming && ignored !== kind && !(ignored === '1' && kind === 'update')
    let mounted = true
    const id = untrack(() => {
      if (progress) {
        if (!online) return
        const message = phase === 'preparing' ? 'version.preparing'
          : phase === 'maintaining_clients' ? 'version.maintainingClients' : 'version.progress'
        return toast.loading(translate(message, {target: progress}), {duration: Infinity, description: ChangelogLink})
      }
      if (result) {
        const clear = () => { if (mounted && update.result === result) update.result = null }
        const options = {onDismiss: clear, onAutoClose: clear, closeButton: true, description: ChangelogLink, componentProps: {detail: result.error}}
        const message = translate(`version.${result.status}`, {target: result.target})
        return result.status === 'succeeded' ? toast(message, options) : toast.error(message, options)
      }
      if (!visible) return
      const refresh = kind === 'refresh'
      const ignore = () => {
        if (!mounted) return
        update.ignored.current = kind
      }
      return toast.warning(translate(refresh ? 'version.refresh' : available ? 'version.available' : 'version.update', {target: dashboardVersion}), {
        class: 'update-notice', duration: Infinity, onDismiss: ignore, description: ChangelogLink,
        action: {
          label: translate(refresh ? 'version.reload' : available ? 'version.now' : 'version.copy'),
          onClick(event) {
            event.preventDefault()
            if (refresh) window.location.reload()
            else if (available) update.confirming = true
            else void copyText('pontia update').then(copied => { if (copied) toast(translate('common.copied')) })
          },
        },
        cancel: {label: translate('version.dismiss'), onClick: ignore},
      })
    })
    const endSuppression = id !== undefined ? suppressStarPrompt() : undefined
    return () => { endSuppression?.(); mounted = false; if (id !== undefined) toast.dismiss(id) }
  })
</script>

<AlertDialog.Root bind:open={update.confirming}>
  <AlertDialog.Content size="sm">
    <AlertDialog.Header>
      <AlertDialog.Title>{$t('version.confirm', {target: dashboardVersion})}</AlertDialog.Title>
      <AlertDialog.Description>{$t('version.reconnect')} <ChangelogLink /></AlertDialog.Description>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel>{$t('common.cancel')}</AlertDialog.Cancel>
      <AlertDialog.Action disabled={!actionable || !!update.pendingTarget} onclick={() => void update.start()}>{$t('version.install')}</AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
