<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import KeyIcon from 'phosphor-svelte/lib/KeyIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import { Button } from '$lib/components/ui/button'
  import { formatDateTime } from '$lib/format'
  import { t, currentLocale } from '$lib/i18n'
  import { useDeviceRuntime } from '../../../../device/context'
  import SecretInputDialog from '../../../../components/chat/SecretInputDialog.svelte'

  const device = useDeviceRuntime()
  const secrets = createQuery(() => ({
    queryKey: ['secrets', device.id],
    queryFn: ({signal}) => device.api.listSecrets(signal),
  }), () => device.queryClient)
  let open = $state(false)
  let initialName = $state('')
  let deleting = $state('')
  let busy = $state(false)
  let error = $state('')

  function edit(name: string) {
    initialName = name
    open = true
  }
  async function remove(name: string) {
    busy = true
    error = ''
    try {
      await device.api.deleteSecret(name)
      deleting = ''
      await secrets.refetch()
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason)
    } finally {
      busy = false
    }
  }
</script>

<section class="space-y-5">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <p class="text-sm text-muted-foreground">{$t('secrets.settingsDescription')}</p>
    <Button onclick={() => edit('')}><PlusIcon />{$t('secrets.add')}</Button>
  </div>
  {#if secrets.isPending}<p>{$t('common.loading')}</p>
  {:else if secrets.error}<p role="alert" class="text-destructive">{secrets.error.message}</p>
  {:else if !secrets.data?.length}<p class="py-6 text-center text-muted-foreground">{$t('secrets.empty')}</p>
  {:else}
    <ul class="divide-y rounded-panel border bg-card">
      {#each secrets.data as secret (secret.name)}
        <li class="flex flex-wrap items-center gap-4 p-4">
          <KeyIcon class="size-5 shrink-0 text-muted-foreground" />
          <div class="min-w-0 flex-1 space-y-1">
            <div class="flex flex-wrap items-baseline gap-x-3"><strong class="break-all font-medium">{secret.name}</strong><code class="text-xs text-muted-foreground">{secret.masked_preview}</code></div>
            <p class="break-all font-mono text-xs text-muted-foreground">{secret.path}</p>
            <p class="text-xs text-muted-foreground">{$t('common.updated')} · {formatDateTime(secret.updated_at,$currentLocale)}</p>
          </div>
          {#if deleting === secret.name}
            <span class="text-sm">{$t('secrets.confirmDelete', {name:secret.name})}</span>
            <Button size="sm" variant="outline" disabled={busy} onclick={() => deleting = ''}>{$t('common.cancel')}</Button>
            <Button size="sm" variant="destructive" disabled={busy} onclick={() => remove(secret.name)}>{$t('common.delete')}</Button>
          {:else}
            <Button size="sm" variant="outline" disabled={busy} onclick={() => edit(secret.name)}>{$t('common.update')}</Button>
            <Button size="sm" variant="ghost" disabled={busy} onclick={() => deleting = secret.name}>{$t('common.delete')}</Button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if error}<p role="alert" class="text-destructive">{error}</p>{/if}
</section>
<SecretInputDialog bind:open {initialName} onConfirm={() => void secrets.refetch()} onClose={() => {}} />
