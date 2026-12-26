<script lang="ts">
  import { showErrorToast } from '$lib/errorToast'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { dashboardRelativePath, navigate, routeParam } from '$lib/navigation'
  import { forgetLastPage } from '$lib/lastPage'
  import { sessionChatTitle } from '$lib/session-chat/sessionChat'
  import * as AlertDialog from '$lib/components/ui/alert-dialog/index.js'
  import { Button } from '$lib/components/ui/button/index.js'
  import { useDeviceRuntime } from '../../device/context'
  import type { Bot } from '../../api/types'
  import { removeCachedBotTimeline } from '$lib/botTimelineCache'

  import { setArchived } from '../../features/bots/archiveBot'
  import { ApiError } from '../../api/errors'
  // ondone also closes the dialogs that opened this one, after deletion or when leaving for a helper.
  let {
    bot,
    onclose,
    ondone,
    archive = false,
  }: { archive?: boolean; bot: Bot; onclose: () => void; ondone: () => void } = $props()
  const device = useDeviceRuntime()
  const blockers = createQuery(
    () => ({
      queryKey: ['bot-deletion-blockers', bot.bot_id],
      queryFn: ({ signal }) => device.api.getBotDeletionBlockers(bot.bot_id, signal),
      staleTime: 0,
    }),
    () => device.queryClient,
  )
  const bots = createQuery(
    () => ({ queryKey: ['bots'], queryFn: ({ signal }) => device.api.listBots(signal) }),
    () => device.queryClient,
  )
  const blocked = $derived(!blockers.data || blockers.data.running || blockers.data.helpers.length > 0)
  const last = $derived(!bot.archived_at && bots.data?.length === 1)
  let busy = $state(false)

  async function confirm() {
    // Removing the Bot from the cache unmounts the dialogs that render this one, so read props first.
    const id = bot.bot_id
    const done = ondone
    const viewing = routeParam('bots') === id
    const managing = dashboardRelativePath().endsWith('/manage')
    busy = true

    try {
      if (archive) {
        await setArchived(device, id, true)
        done()
        return
      }
      await device.api.deleteBot(id)
    } catch (failure) {
      if (failure instanceof ApiError && failure.code === 'last_active_bot') {
        showErrorToast($t('bots.lastActive'))
        void bots.refetch()
      } else showErrorToast(failure)
      busy = false
      void blockers.refetch()
      return
    }
    device.queryClient.setQueryData<Bot[]>(['bots'], (current) => current?.filter((item) => item.bot_id !== id))
    device.queryClient.removeQueries({ queryKey: ['bot-summary', id] })
    forgetLastPage(device.id, { kind: 'bot', id })
    void device.queryClient.invalidateQueries({ queryKey: ['bots'] })
    done()
    // Leaving the deleted Bot's chat opens the first remaining Bot, or the first-Bot setup when none is left.
    if (viewing) await navigate(managing ? '/bots' : '/bot', undefined, { replaceState: true })
    // After navigation the deleted Bot's chat has closed and cannot write its cache again.
    await removeCachedBotTimeline(device.id, id)
  }

  function openHelper(sessionId: string) {
    ondone()
    void navigate(`/chat/${encodeURIComponent(sessionId)}`)
  }
</script>

<AlertDialog.Root
  open
  onOpenChange={(open) => {
    if (!open && !busy) onclose()
  }}
>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title class="break-words">
        {$t(archive ? 'bots.archiveTitle' : 'bots.deleteTitle', { name: bot.name })}
      </AlertDialog.Title>
      <AlertDialog.Description class="grid gap-2 text-left">
        {#if archive}
          <span>{$t('bots.archiveDescription')}</span>
          <span>{$t('bots.archiveEffect')}</span>
          <span>{$t('bots.archiveAutomation')}</span>
          {#if last}<span role="alert">{$t('bots.lastActive')}</span>{/if}
        {:else}
          <span>{$t('bots.deleteDescription')}</span>
          <span>{$t('bots.deleteKeeps')}</span>
          {#if last}<span>{$t('bots.deleteLast')}</span>{/if}
        {/if}
      </AlertDialog.Description>
    </AlertDialog.Header>
    {#if blockers.isError}
      <ErrorToast message={blockers.error} retry={() => blockers.refetch()} />
    {:else if blockers.data?.running}
      <p role="alert" class="text-sm text-destructive">{$t('bots.deleteRunning')}</p>
    {/if}
    {#if blockers.data?.helpers.length}
      <div class="grid gap-2" role="alert">
        <p class="text-sm text-destructive">{$t(archive ? 'bots.archiveHelpersOpen' : 'bots.deleteHelpersOpen')}</p>
        <ul class="grid gap-1" aria-label={$t('bots.openHelpers')}>
          {#each blockers.data.helpers as helper (helper.session_id)}
            <li>
              <Button
                variant="ghost"
                size="sm"
                class="h-auto w-full justify-start py-1.5 text-left font-normal whitespace-normal [overflow-wrap:anywhere]"
                onclick={() => openHelper(helper.session_id)}
              >
                {sessionChatTitle(helper, $t)}
              </Button>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
    <AlertDialog.Footer>
      <AlertDialog.Cancel disabled={busy}>{$t('common.cancel')}</AlertDialog.Cancel>
      <Button
        variant={archive ? 'default' : 'destructive'}
        disabled={blocked || blockers.isFetching || busy || (archive && (!bots.data || last))}
        onclick={() => void confirm()}
      >
        {$t(archive ? 'bots.archive' : busy ? 'bots.deleting' : 'bots.delete')}
      </Button>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
