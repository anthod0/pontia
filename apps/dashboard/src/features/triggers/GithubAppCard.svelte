<script lang="ts">
  import { toast } from 'svelte-sonner'
  import { t, currentLocale } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Alert from '$lib/components/ui/alert-dialog'
  import { ApiError } from '../../api/errors'
  import type { GithubApp } from '../../api/triggers'
  import { useDeviceRuntime } from '../../device/context'
  import { date, triggerError } from './model'
  import { refresh } from './queries'
  let { app, install, removed }: { app: GithubApp; install?: () => void; removed?: () => void } = $props()
  const device = useDeviceRuntime()
  const hook = $derived(app.webhook)
  let dialog = $state<'rotate' | 'unlink' | 'force' | 'secret' | 'url'>()
  let count = $state(0)
  let value = $state('')
  let url = $state('')
  let busy = $state(false)
  function close() {
    dialog = undefined
    value = ''
    url = ''
  }
  async function run(action: 'renew' | 'rotate' | 'unlink' | 'force' | 'secret') {
    busy = true
    const id = app.app_record_id
    try {
      if (action === 'renew' || action === 'rotate') {
        const signed = await device.api.signGithub(id, action)
        url = signed.webhook.hook_url!
        dialog = 'url'
      } else if (action === 'secret') {
        await device.api.githubSecret(id, value)
        toast.success($t('github.updated'))
        close()
      } else {
        const advanced = app.settings_url + '/advanced'
        await device.api.unlinkGithub(id, action === 'force')
        close()
        await refresh(device)
        toast.success($t('github.disconnected'), {
          action: {
            label: $t('github.advanced'),
            onClick: () => window.open(advanced, '_blank', 'noopener,noreferrer'),
          },
        })
        removed?.()
        return
      }
      await refresh(device)
    } catch (e) {
      if (action === 'unlink' && e instanceof ApiError && e.status === 409 && e.code === 'app_in_use') {
        count = Number(e.meta?.trigger_count)
        dialog = 'force'
      } else toast.error(triggerError(e, $t))
    } finally {
      busy = false
    }
  }
</script>

{#snippet settings()}
  <a class="text-primary underline" href={app.settings_url} target="_blank" rel="noreferrer">
    {$t('github.settings')} ↗
  </a>
{/snippet}
<div class="grid min-w-0 gap-2 wrap-anywhere">
  <div class="flex flex-wrap items-center gap-2">
    <span class={['size-2 rounded-full', app.installation_count ? 'bg-emerald-500' : 'bg-warning']}></span>
    <strong>{app.name}</strong>
    {#if app.installation_count}
      <span class="text-muted-foreground" title={app.installed_repos.join(', ')}>
        {$t('github.installed', { n: app.installed_repos.length })}
      </span>
    {:else}{$t('github.pending')}{/if}
    {#if install}<Button
        class="min-h-9 h-auto py-2 whitespace-normal"
        variant={app.installation_count ? 'link' : 'default'}
        onclick={install}
      >
        {$t(app.installation_count ? 'github.choose' : 'github.install')} ↗
      </Button>
    {:else}<a class="text-primary underline" href={app.install_url} target="_blank" rel="noreferrer">
        {$t('github.choose')} ↗
      </a>{/if}
  </div>
  {#if hook.token_status !== 'active'}<p class="text-warning-foreground">
      {$t(`hook.${hook.token_status}`)}
    </p>{/if}
  <details open={!install || hook.token_status !== 'active'}>
    <summary class="cursor-pointer text-muted-foreground">{$t('github.manage')}</summary>
    <div class="mt-3 grid gap-2">
      <p>{$t('hook.expiry')} · {new Date(hook.token_expires_at).toLocaleString($currentLocale)}</p>
      <p class="text-muted-foreground">
        {$t('hook.received')} · {date(hook.last_received_at, $currentLocale)} · {$t('github.ping')} · {date(
          hook.last_ping_at,
          $currentLocale,
        )}
      </p>
      {#if hook.last_auth_error}<p class="text-destructive">
          {$t('hook.auth')} · {hook.last_auth_error}
        </p>{/if}
      {@render settings()}
      <div class="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" disabled={busy} onclick={() => run('renew')}>
          {$t('hook.renew')}
        </Button>
        <Button size="sm" variant="outline" disabled={busy} onclick={() => (dialog = 'rotate')}>
          {$t('hook.rotate')}
        </Button>
        <Button size="sm" variant="outline" disabled={busy} onclick={() => (dialog = 'secret')}>
          {$t('github.secret')}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          class="text-destructive"
          disabled={busy}
          onclick={() => (dialog = 'unlink')}
        >
          {$t('github.unlink')}
        </Button>
      </div>
    </div>
  </details>
</div>
<Alert.Root
  open={!!dialog}
  onOpenChange={(open) => {
    if (!open && !busy) close()
  }}
>
  <Alert.Content>
    {#if dialog}
      {@const action = dialog}
      <Alert.Title>{$t(action === 'rotate' ? 'hook.rotate' : `github.${action}`)} · {app.name}</Alert.Title>
      {#if action === 'url'}
        <Alert.Description>{$t('hook.updated')}</Alert.Description>
        <div class="flex min-w-0 gap-2">
          <Input class="min-w-0" readonly aria-label={$t('github.url')} value={url} /><Button
            onclick={async () => {
              try {
                await navigator.clipboard.writeText(url)
                toast.success($t('common.copied'))
              } catch {
                toast.error($t('hook.copyFailed'))
              }
            }}
          >
            {$t('common.copy')}
          </Button>
        </div>
        {@render settings()}
      {:else if action === 'secret'}
        <Alert.Description>{$t('github.sync')}</Alert.Description>
        <Input type="password" autocomplete="new-password" aria-label={$t('github.secret')} bind:value />
      {:else}
        <Alert.Description>
          {$t(`github.${action}Warning`, { n: action === 'force' ? count : hook.trigger_count })}
        </Alert.Description>
      {/if}
      <Alert.Footer>
        <Alert.Cancel disabled={busy}>{$t(action === 'url' ? 'common.close' : 'common.cancel')}</Alert.Cancel>
        {#if action !== 'url'}<Button
            variant={action === 'secret' ? 'default' : 'destructive'}
            disabled={busy || (action === 'secret' && !value.trim())}
            onclick={() => run(action)}
          >
            {$t(action === 'rotate' ? 'hook.rotate' : `github.${action}`)}
          </Button>{/if}
      </Alert.Footer>
    {/if}
  </Alert.Content>
</Alert.Root>
