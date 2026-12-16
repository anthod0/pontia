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
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import * as Dialog from '$lib/components/ui/dialog'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import More from 'phosphor-svelte/lib/DotsThreeIcon'
  let { app, removed }: { app: GithubApp; removed?: () => void } = $props()
  const stack = useMobileStack()
  let managing = $state(false)
  const actions = ['renew', 'rotate', 'secret'] as const
  type Action = (typeof actions)[number] | 'unlink'
  function choose(action: Action) {
    function apply() {
      managing = false
      if (action === 'renew') void run(action)
      else dialog = action
    }
    if (stack && managing) stack.back(apply)
    else apply()
  }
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
{#snippet info()}
  <p class="text-13 text-muted-foreground wrap-anywhere">
    {$t(`hook.${hook.token_status}`)} · {$t('hook.expiry')} · {new Date(hook.token_expires_at).toLocaleString(
      $currentLocale,
    )}
    · {$t('hook.received')} · {date(hook.last_received_at, $currentLocale)} · {$t('github.ping')} · {date(
      hook.last_ping_at,
      $currentLocale,
    )}
  </p>
{/snippet}
{#snippet buttons()}
  {#each actions as action}
    <Button
      size="sm"
      variant="outline"
      class="max-md:min-h-11"
      disabled={busy}
      onclick={() => choose(action)}
    >
      {$t(action === 'secret' ? 'github.secret' : `hook.${action}`)}
    </Button>
  {/each}
  {@render settings()}
  <Button
    size="sm"
    variant="ghost"
    class="text-destructive max-md:min-h-11"
    disabled={busy}
    onclick={() => choose('unlink')}
  >
    {$t('github.unlink')}
  </Button>
{/snippet}
{#if removed}
  {#if hook.token_status !== 'active'}<span class="text-13 text-warning-foreground">
      {$t(`hook.${hook.token_status}`)}
    </span>{/if}
  {#if isMobileShell()}
    <Button aria-label={$t('github.manage')} size="icon" variant="ghost" onclick={() => (managing = true)}>
      <More />
    </Button>
    <Dialog.Root bind:open={managing}>
      <ResponsiveDialog mode="sheet" dismiss={() => (managing = false)}>
        <Dialog.Title>{$t('github.manage')} · {app.name}</Dialog.Title>
        <div class="grid gap-2 py-3">{@render info()}{@render buttons()}</div>
      </ResponsiveDialog>
    </Dialog.Root>
  {:else}
    <Menu.Root>
      <Menu.Trigger
        class="grid size-8 place-items-center rounded-action hover:bg-muted"
        aria-label={$t('github.manage')}
      >
        <More size={20} />
      </Menu.Trigger>
      <Menu.Content align="end" class="w-72">
        <div class="px-2 py-1">{@render info()}</div>
        <Menu.Separator />
        {#each actions as action}
          <Menu.Item disabled={busy} onSelect={() => choose(action)}>
            {$t(action === 'secret' ? 'github.secret' : `hook.${action}`)}
          </Menu.Item>
        {/each}
        <Menu.Item>
          {#snippet child({ props })}<a {...props} href={app.settings_url} target="_blank" rel="noreferrer">
              {$t('github.settings')} ↗
            </a>{/snippet}
        </Menu.Item>
        <Menu.Separator />
        <Menu.Item disabled={busy} variant="destructive" onSelect={() => choose('unlink')}>
          {$t('github.unlink')}
        </Menu.Item>
      </Menu.Content>
    </Menu.Root>
  {/if}
{:else}
  <div class="grid min-w-0 gap-2 wrap-anywhere">
    <div class="flex flex-wrap items-center gap-2">
      <span class={['size-2 rounded-full', app.installation_count ? 'bg-emerald-500' : 'bg-warning']}></span>
      <strong>{app.name}</strong>
      <span class="text-muted-foreground" title={app.installed_repos.join(', ')}>
        {app.installation_count
          ? $t('github.installed', { n: app.installed_repos.length })
          : $t('github.pending')}
      </span>
      <a class="text-primary underline" href={app.install_url} target="_blank" rel="noreferrer">
        {$t('github.choose')} ↗
      </a>
    </div>
    {@render info()}
    <div class="flex flex-wrap items-center gap-2">{@render buttons()}</div>
  </div>
{/if}
{#if hook.last_auth_error}<p class="w-full wrap-anywhere text-destructive">
    {$t('hook.auth')} · {hook.last_auth_error}
  </p>{/if}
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
