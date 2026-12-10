<script lang="ts">
  import { untrack } from 'svelte'
  import type { FailureInfo } from '../../api/types'
  import { t } from '$lib/i18n'
  import * as Alert from '$lib/components/ui/alert'
  import * as Collapsible from '$lib/components/ui/collapsible'
  import { Badge } from '$lib/components/ui/badge'
  import { Button } from '$lib/components/ui/button'
  import MessageTime from './MessageTime.svelte'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import KeyIcon from 'phosphor-svelte/lib/KeyIcon'
  import CoinsIcon from 'phosphor-svelte/lib/CoinsIcon'
  import CpuIcon from 'phosphor-svelte/lib/CpuIcon'
  import WifiSlashIcon from 'phosphor-svelte/lib/WifiSlashIcon'
  import TerminalIcon from 'phosphor-svelte/lib/TerminalIcon'
  import PlugsIcon from 'phosphor-svelte/lib/PlugsIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import { copyText } from '$lib/copyText'

  let { failure, sessionId, turnId, eventType, time, client, expanded = false, startup = false, recovered = false, onretry, onlogin, onmodel, modelActionLabel, onopensession }: {
    failure: FailureInfo
    sessionId?: string | null
    turnId?: string
    eventType?: string
    time?: string | null
    client?: string
    expanded?: boolean
    startup?: boolean
    recovered?: boolean
    onretry?: () => Promise<void>
    onlogin?: () => Promise<void>
    onmodel?: () => void
    modelActionLabel?: string
    onopensession?: () => void
  } = $props()
  const icons = { auth: KeyIcon, quota: CoinsIcon, model: CpuIcon, network: WifiSlashIcon, client_process: TerminalIcon, protocol: PlugsIcon, unknown: WarningCircleIcon }
  const Icon = $derived(icons[failure.category])
  let open = $state(untrack(() => expanded))
  let pending = $state(false)
  let actionError = $state('')
  let copied = $state(false)
  const modelFailure = $derived(failure.category === 'model' || failure.category === 'quota')
  const diagnostics = $derived(JSON.stringify({ ...failure, client, session_id: sessionId, turn_id: turnId, event_type: eventType, time }, null, 2))
  async function run(action?: () => Promise<void>) {
    if (pending || !action) return
    pending = true
    actionError = ''
    try {
      await action()
    } catch (error) {
      actionError = error instanceof Error ? error.message : String(error)
    } finally {
      pending = false
    }
  }
</script>

{#if recovered}
  <p class="text-xs text-muted-foreground">{$t('failure.recovered')} · {failure.summary}</p>
{:else}
  <Alert.Root class="my-2 border-destructive/25 bg-destructive/[0.035] dark:border-destructive/30 dark:bg-destructive/[0.06]">
    <Icon class="size-7 rounded-full bg-destructive/10 p-1.5 text-destructive"/>
    <Alert.Title class="line-clamp-none break-words text-sm font-medium">{failure.summary} {#if time}<MessageTime value={time}/>{/if}</Alert.Title>
    <Alert.Description class="min-w-0">
      <div class="flex flex-wrap items-center gap-2"><Badge variant="outline" class="bg-destructive/10">{$t(`failure.${failure.category}`)}</Badge>{#if failure.code}<code>{failure.code}</code>{/if}{client ?? ''}</div>
      <Collapsible.Root bind:open class="w-full">
        <div class="flex flex-wrap items-center gap-2">
          {#if startup && onretry}
            <Button size="sm" disabled={pending} onclick={() => run(onretry)}>
              {#if pending}<SpinnerGapIcon class="animate-spin"/>{/if}{$t('common.retry')}
            </Button>
          {/if}
          {#if failure.category === 'auth' && onlogin}
            <Button size="sm" variant={startup ? 'outline' : 'default'} disabled={pending} onclick={() => run(onlogin)}>
              {$t('failure.login', { client: client ?? '' })}
            </Button>
          {/if}
          {#if modelFailure && onmodel}
            <Button size="sm" variant={startup ? 'outline' : 'default'} onclick={onmodel}>{modelActionLabel ?? $t('failure.modelAction')}</Button>
          {/if}
          {#if !startup && onretry && (failure.retryable || !modelFailure)}
            <Button size="sm" variant={modelFailure || failure.category === 'auth' ? 'outline' : 'default'} disabled={pending} onclick={() => run(onretry)}>
              {#if pending}<SpinnerGapIcon class="animate-spin"/>{/if}{$t('common.retry')}
            </Button>
          {/if}
          {#if onopensession && !modelFailure && failure.category !== 'auth'}
            <Button size="sm" variant="outline" onclick={onopensession}>{$t('workflows.openSession')}</Button>
          {/if}
          <Collapsible.Trigger class="text-xs underline">{$t('failure.details')}</Collapsible.Trigger>
        </div>
        <Collapsible.Content>
          {#if failure.detail}<pre class="max-h-[196px] overflow-auto whitespace-pre-wrap break-words py-2 font-mono text-xs">{failure.detail}</pre>{/if}
          <div class="break-all font-mono text-xs">{[sessionId && `Session · ${sessionId}`, turnId && `Turn · ${turnId}`, eventType, time].filter(Boolean).join(' · ')}</div>
          <Button size="xs" variant="ghost" onclick={async () => copied = await copyText(diagnostics)}>{$t(copied ? 'common.copied' : 'failure.copy')}</Button>
        </Collapsible.Content>
      </Collapsible.Root>
      {#if actionError}<p role="alert">{actionError}</p>{/if}
    </Alert.Description>
  </Alert.Root>
{/if}
