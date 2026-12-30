<script lang="ts">
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import MobileAction from '../../../../shell/mobile/MobileAction.svelte'
  import { onDestroy } from 'svelte'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import EyeIcon from 'phosphor-svelte/lib/EyeIcon'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  import { copyText } from '$lib/copyText'
  import { toast } from 'svelte-sonner'
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import KeyIcon from 'phosphor-svelte/lib/KeyIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import ShieldCheckIcon from 'phosphor-svelte/lib/ShieldCheckIcon'
  import { Button } from '$lib/components/ui/button'
  import * as Item from '$lib/components/ui/item/index.js'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js'
  import * as AlertDialog from '$lib/components/ui/alert-dialog/index.js'
  import { Skeleton } from '$lib/components/ui/skeleton/index.js'
  import { formatRelativeTime } from '$lib/format'
  import { t, currentLocale } from '$lib/i18n'
  import { useDeviceRuntime } from '../../../../device/context'
  import type { DeviceSecret } from '../../../../api/types'
  import RevealedSecret from './RevealedSecret.svelte'
  import SecretInputDialog from '../../../../components/chat/SecretInputDialog.svelte'

  const device = useDeviceRuntime()
  const secrets = createInfiniteQuery(() => ({
    queryKey: ['secrets', device.id],
    queryFn: ({pageParam, signal}) => device.api.listSecrets({cursor: pageParam, signal}),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: page => page.next_cursor ?? undefined,
  }), () => device.queryClient)
  const rows = $derived(secrets.data?.pages.flatMap(page => page.secrets) ?? [])
  let open = $state(false)
  let editing = $state<DeviceSecret | null>(null)
  let deleting = $state<DeviceSecret | null>(null)

  const row = 'grid min-h-14 grid-cols-[minmax(0,1fr)_auto] gap-x-3 gap-y-0.5 rounded-none px-0 py-2.5'
  const separator = 'my-0 bg-foreground/6 dark:bg-foreground/7'
  const directory = $derived(rows[0]?.path.replace(/\/[^/]+$/, '') ?? '')

  let revealed = $state<{name: string, value: string} | null>(null)
  let pendingName = $state('')
  let request: AbortController | undefined
  let busy = $state(false)
  let deleteError = $state('')

  function hide() {
    request?.abort()
    request = undefined
    pendingName = ''
    revealed = null
  }
  onDestroy(hide)

  async function copy(value: string) {
    if (await copyText(value)) toast.success($t('common.copied'))
    else toast.error($t('secrets.copyFailed'))
  }

  async function read(name: string, action: 'view' | 'copy') {
    const closing = action === 'view' && (revealed?.name === name || pendingName === name)
    hide()
    if (closing) return
    const controller = new AbortController()
    request = controller
    if (action === 'view') pendingName = name
    try {
      const value = await device.api.readSecretValue(name, controller.signal)
      if (controller.signal.aborted) return
      if (action === 'view') revealed = {name, value}
      else await copy(value)
    } catch {
      if (!controller.signal.aborted) toast.error($t('secrets.readFailed'))
    } finally {
      if (request === controller) {
        request = undefined
        pendingName = ''
      }
    }
  }
  function edit(secret: DeviceSecret | null) {
    hide()
    editing = secret
    open = true
  }
  function confirmDelete(secret: DeviceSecret) {
    hide()
    deleteError = ''
    deleting = secret
  }
  async function remove(event: MouseEvent) {
    event.preventDefault()
    if (!deleting || busy) return
    busy = true
    deleteError = ''
    try {
      await device.api.deleteSecret(deleting.name)
      deleting = null
      await secrets.refetch()
    } catch (error) {
      deleteError = error instanceof Error ? error.message : String(error)
    } finally {
      busy = false
    }
  }
</script>

<svelte:document onvisibilitychange={() => { if (document.hidden) hide() }} />
<svelte:window onpagehide={hide} />

<section class="mx-auto max-w-4xl">
  <div class="mb-7 flex items-center justify-between gap-4">
    <p class="text-sm text-muted-foreground">{$t('secrets.settingsDescription')}</p>
    {#if isMobileShell()}
      <MobileAction label={$t('secrets.add')} onclick={() => edit(null)} />
    {:else if rows.length || secrets.hasNextPage}
      <Button class="shrink-0" onclick={() => edit(null)}><PlusIcon data-icon="inline-start" />{$t('secrets.add')}</Button>
    {/if}
  </div>

  {#if secrets.isPending}
    <div role="status" class="divide-y divide-foreground/6 dark:divide-foreground/7">
      {#each [96, 72, 120] as width, index (index)}
        <div class="flex min-h-14 items-center gap-3 py-2.5">
          <div class="flex-1 space-y-1.5"><Skeleton class="h-3.5" style="width:{width}px" /><Skeleton class="h-2.5" style="width:{width + 110}px" /></div>
          <Skeleton class="h-7 w-12 rounded-action" />
        </div>
      {/each}
    </div>
  {:else if secrets.error && !secrets.isFetchNextPageError}
    <p role="alert" class="text-destructive">{secrets.error.message}</p>
  {:else if !rows.length && !secrets.hasNextPage}
    <Empty.Root class="py-8">
      <Empty.Header>
        <Empty.Media variant="icon"><KeyIcon /></Empty.Media>
        <Empty.Title>{$t('secrets.empty')}</Empty.Title>
        <Empty.Description>{$t('secrets.emptyDescription')}</Empty.Description>
      </Empty.Header>
      {#if !isMobileShell()}<Empty.Content>
        <Button onclick={() => edit(null)}><PlusIcon data-icon="inline-start" />{$t('secrets.add')}</Button>
      </Empty.Content>{/if}
    </Empty.Root>
  {:else}
    <h3 class="mb-0.5 text-xs font-medium text-muted-foreground">{$t('secrets.deviceGroup', {count: rows.length})}</h3>
    <Item.Group class="gap-0">
      {#each rows as secret, index (secret.name)}
        {@const viewLabel = $t(revealed?.name === secret.name || pendingName === secret.name ? 'secrets.hideValue' : 'secrets.viewValue', {name: secret.name})}
        {@const rotateLabel = $t('secrets.rotateTitle', {name: secret.name})}
        {@const moreLabel = $t('secrets.more', {name: secret.name})}
        {#if index > 0}<Item.Separator class={separator} />{/if}
        <Item.Root class={row}>
          <Item.Content class="min-w-0 flex-row flex-wrap items-center gap-x-2 gap-y-0.5 sm:flex-nowrap">
            <Item.Title class="block min-w-0 truncate text-heading" title={secret.name}>{secret.name}</Item.Title>
            <time class="shrink-0 text-xs text-muted-foreground" datetime={secret.updated_at}>
              {$t('secrets.updated', {time: formatRelativeTime(secret.updated_at, $currentLocale)})}
            </time>
          </Item.Content>
          <Item.Actions class="shrink-0 gap-1 text-muted-foreground">
            <Button size="icon-sm" variant="ghost" aria-label={viewLabel} title={viewLabel} aria-expanded={revealed?.name === secret.name} onclick={() => read(secret.name, 'view')}>
              {#if revealed?.name === secret.name}<EyeSlashIcon />{:else}<EyeIcon />{/if}
            </Button>
            <DropdownMenu.Root>
              <DropdownMenu.Trigger>
                {#snippet child({ props })}
                  <Button {...props} size="icon-sm" variant="ghost" aria-label={moreLabel} title={moreLabel}><DotsThreeVerticalIcon weight="bold" /></Button>
                {/snippet}
              </DropdownMenu.Trigger>
              <DropdownMenu.Content align="end" class="min-w-40">
                <DropdownMenu.Item onclick={() => edit(secret)}><ArrowClockwiseIcon />{rotateLabel}</DropdownMenu.Item>
                <DropdownMenu.Item onclick={() => read(secret.name, 'copy')}><CopyIcon />{$t('secrets.copyValue')}</DropdownMenu.Item>
                <DropdownMenu.Item onclick={() => copy(secret.path)}><CopyIcon />{$t('secrets.copyPath')}</DropdownMenu.Item>
                <DropdownMenu.Separator />
                <DropdownMenu.Item variant="destructive" onclick={() => confirmDelete(secret)}><TrashIcon />{$t('common.delete')}</DropdownMenu.Item>
              </DropdownMenu.Content>
            </DropdownMenu.Root>
          </Item.Actions>
          {#if revealed?.name === secret.name}
            <RevealedSecret value={revealed.value} />
          {:else}
            <Item.Description class="col-span-full line-clamp-none wrap-anywhere font-mono text-xs leading-6">
              {secret.masked_preview}
            </Item.Description>
          {/if}
        </Item.Root>
      {/each}
    </Item.Group>
    {#if secrets.hasNextPage}
      <div class="py-2 text-center">
        <Button variant="outline" size="sm" disabled={secrets.isFetching} onclick={() => secrets.fetchNextPage()}>
          {secrets.isFetchingNextPage ? $t('common.loading') : secrets.isFetchNextPageError ? $t('common.retry') : $t('common.loadMore')}
        </Button>
      </div>
    {/if}
    {#if directory}
      <p class="mt-3 flex items-center gap-1.5 border-t border-foreground/6 pt-4 text-xs text-muted-foreground dark:border-foreground/7">
        <ShieldCheckIcon class="size-3.5 shrink-0" />
        <span>{$t('secrets.fileLocation')} <span class="font-mono">{directory}</span></span>
      </p>
    {/if}
  {/if}
</section>

<SecretInputDialog bind:open {editing} onConfirm={() => void secrets.refetch()} onClose={() => {}} />

<AlertDialog.Root open={!!deleting} onOpenChange={(next) => { if (!next && !busy) deleting = null }}>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title class="wrap-anywhere">{$t('secrets.confirmDelete', {name: deleting?.name ?? ''})}</AlertDialog.Title>
      <AlertDialog.Description>{$t('secrets.deleteDescription')}</AlertDialog.Description>
    </AlertDialog.Header>
    {#if deleteError}<p role="alert" class="wrap-anywhere text-sm text-destructive">{deleteError}</p>{/if}
    <AlertDialog.Footer class="mx-0 mb-0 border-0 bg-transparent p-0">
      <AlertDialog.Cancel disabled={busy}>{$t('common.cancel')}</AlertDialog.Cancel>
      <AlertDialog.Action disabled={busy} onclick={remove} variant="destructive">{$t('common.delete')}</AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
