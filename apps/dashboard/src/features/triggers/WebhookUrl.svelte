<script lang="ts">
  import { toast } from 'svelte-sonner'
  import { t, currentLocale } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { useDeviceRuntime } from '../../device/context'
  import type { WebhookInfo } from '../../api/triggers'
  import { refresh } from './queries'
  import { triggerError } from './model'
  let { info, id }: { info: WebhookInfo; id: string } = $props()
  const device = useDeviceRuntime()
  let busy = $state(false)
  let confirmRotate = $state(false)
  async function copy() {
    try {
      await navigator.clipboard.writeText(info.hook_url!)
      toast.success($t('common.copied'))
    } catch {
      toast.error($t('hook.copyFailed'))
    }
  }
  async function replace(action: 'renew' | 'rotate') {
    busy = true
    try {
      const result = await device.api.replaceWebhookUrl(id, action)
      device.queryClient.setQueryData([device.id, 'triggers', id], result)
      await refresh(device)
      toast.success($t('hook.updated'))
    } catch (e) {
      toast.error(triggerError(e, $t))
    } finally {
      busy = false
      confirmRotate = false
    }
  }
</script>

<div class="grid min-w-0 gap-2">
  <strong>Webhook URL</strong>
  {#if info.hook_url}
    <div class="flex min-w-0 gap-2">
      <Input
        readonly
        aria-label="Webhook URL"
        class="min-w-0 font-mono text-xs"
        value={info.hook_url}
      /><Button variant="outline" onclick={copy}>{$t('common.copy')}</Button>
    </div>
  {/if}
  <div class="flex flex-wrap items-center gap-2">
    <small class="mr-auto text-muted-foreground">
      {$t(`hook.${info.token_status}`)} · {$t('hook.expiry')} · {new Date(
        info.token_expires_at,
      ).toLocaleString($currentLocale)}
    </small>
    {#if confirmRotate}
      <p class="w-full text-destructive">{$t('hook.confirm')}</p>
      <div class="ml-auto flex gap-2">
        <Button variant="ghost" disabled={busy} onclick={() => (confirmRotate = false)}>
          {$t('common.cancel')}
        </Button>
        <Button variant="destructive" disabled={busy} onclick={() => replace('rotate')}>
          {$t('hook.rotate')}
        </Button>
      </div>
    {:else}
      <div class="ml-auto flex gap-2">
        <Button variant="outline" disabled={busy} onclick={() => replace('renew')}>{$t('hook.renew')}</Button>
        <Button variant="outline" disabled={busy} onclick={() => (confirmRotate = true)}>
          {$t('hook.rotate')}
        </Button>
      </div>
    {/if}
  </div>
  {#if info.last_auth_error}<small class="text-destructive">
      {$t('hook.auth')} · {info.last_auth_error}
      {info.last_auth_error_at ? new Date(info.last_auth_error_at).toLocaleString($currentLocale) : ''}
    </small>{/if}
</div>
