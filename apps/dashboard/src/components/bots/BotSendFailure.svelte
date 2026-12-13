<script lang="ts">
  import type { Snippet } from 'svelte'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import SignInIcon from 'phosphor-svelte/lib/SignInIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import SwapIcon from 'phosphor-svelte/lib/SwapIcon'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { copyText } from '$lib/copyText'
  import { failureActions, failureDot, failureCount, recoveryClass } from '$lib/components/failureActions'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import * as Collapsible from '$lib/components/ui/collapsible'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import type { BotMessage, FailureInfo } from '../../api/types'
  import { clientDisplayName } from '../../clients'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import type BotMessageActions from './BotMessageActions.svelte'
  import BotRecovery from './BotRecovery.svelte'

  let { chat, entry, mobile, menu, onmenu }: {
    chat: BotChatController
    entry: BotMessage
    mobile: boolean
    menu: Snippet
    onmenu: ReturnType<typeof BotMessageActions>['openMenu']
  } = $props()

  const local = $derived(entry.id.startsWith('local:'))
  const status = $derived(chat.sendStatus(entry.id))
  const failure: FailureInfo = $derived(status.failure ?? entry.failure ?? {
    category:'unknown', summary:$t('bots.sendFailed'), retryable:true,
  })
  const bot = $derived(chat.timeline.bot)
  const client = $derived(bot ? clientDisplayName(bot.client_type) : '')
  // Messages do not identify a historical session. Only link the current main conversation.
  const session = $derived(local || chat.view.topic || entry.topics?.length ? null : chat.timeline.noticeSession)
  const reason = $derived.by(() => {
    if ((local || status.failure) && failure.code) return $t('failure.httpReason',{code:failure.code})
    switch (failure.category) {
      case 'auth': return $t('failure.authReason',{client})
      case 'network': return $t('failure.networkReason')
      case 'quota': return $t('failure.quotaReason')
      case 'model': return $t('failure.modelReason')
      default: return mobile ? '' : failure.summary.split('\n',1)[0]
    }
  })
  const lines = $derived.by(() => {
    if (!failure.detail) return []
    const stack = failure.detail.trimEnd().split(/\r?\n/)
    if (stack[0]?.trim() === failure.summary.trim()) stack.shift()
    return stack
  })
  let open = $state(false)
  let showAll = $state(false)
  let busy = $state(false)
  let actionError = $state('')
  let copied = $state(false)

  async function copy() {
    copied = await copyText(JSON.stringify({...failure, client, time:entry.created_at, current_session_id:session}, null, 2))
    actionError = copied ? '' : $t('files.copyFailed')
  }
  async function run(action: () => void | Promise<void>) {
    if (busy) return
    busy = true
    actionError = ''
    open = showAll = copied = false
    try { await action() }
    catch(error) { actionError = error instanceof Error ? error.message : String(error) }
    finally { busy = false }
  }
</script>

{#snippet tools(close:(action:()=>void)=>void)}
  {@const style = mobile ? 'h-11 flex-1 rounded-full' : 'px-1 text-muted-foreground'}
  <Button size={mobile?'sm':'xs'} variant={mobile?'outline':'ghost'} class={style} onclick={copy}>
    <CopyIcon/>{$t(copied ? 'common.copied' : 'failure.copy')}
  </Button>
  {#if session}
    <Button size={mobile?'sm':'xs'} variant={mobile?'outline':'ghost'} class={style} onclick={()=>close(()=>navigate('/chat/'+encodeURIComponent(session!)))}>
      <ArrowSquareOutIcon/>{$t('failure.viewSession')}
    </Button>
  {/if}
{/snippet}

{#snippet diagnostic()}
  <p class={['whitespace-pre-wrap wrap-anywhere text-foreground',mobile?'text-sm leading-[21px]':'text-13 leading-5']}>{failure.summary}</p>
  {#if lines.length}
    <div class={mobile?'rounded-item bg-muted p-3':''}>
      <pre class="whitespace-pre-wrap wrap-anywhere font-mono text-[11.5px] leading-[18px]">{(showAll ? lines : lines.slice(0,3)).join('\n')}</pre>
      {#if !showAll && lines.length > 3}
        <Button size="xs" variant="ghost" class={['px-0', mobile && 'h-11']} onclick={() => showAll = true}>
          {$t('failure.remaining',{count:lines.length-3})}<CaretDownIcon/>
        </Button>
      {/if}
    </div>
  {/if}
  {#if !mobile || session || failure.code}
  <dl class={['grid gap-x-3 gap-y-1 wrap-anywhere [&_dd]:text-foreground', mobile?'grid-cols-[auto_1fr]':'grid-cols-[auto_minmax(0,1fr)_auto_minmax(0,1fr)] text-[11px]']}>
    {#if !mobile}
      <dt>{$t('failure.category')}</dt><dd>{$t(`failure.${failure.category}`)}</dd>
      {#if failure.code}<dt>{$t('failure.code')}</dt><dd class="font-mono">{failure.code}</dd>{/if}
      {#if client}<dt class="col-start-1">{$t('failure.client')}</dt><dd>{client}</dd>{/if}
      <dt>{$t('failure.time')}</dt><dd><MessageTime value={entry.created_at} class="px-0"/></dd>
    {:else if failure.code}<dt>{$t('failure.code')}</dt><dd class="font-mono">{failure.code}</dd>{/if}
    {#if session}<dt class="col-start-1">{$t('failure.currentSession')}</dt><dd class={!mobile?'col-span-3 font-mono':'font-mono'}>{session}</dd>{/if}
  </dl>
  {/if}
  {#if local}<p>{$t('failure.localOnly')}</p>{/if}
{/snippet}

<BotRecovery {chat}>
  {#snippet children(login,model)}
    {@const actions = failureActions(failure,{login,model,retry:()=>chat.retry(entry.id)})}
    {#snippet action(action: () => void | Promise<void>, close?: (action: () => void) => void)}
      {@const main = action === actions.primary}
      <Button size={mobile?'sm':'xs'} variant={close && main?'default':main?'outline':'ghost'}
        class={close ? 'h-11 w-full rounded-full text-sm' : main ? [recoveryClass, 'min-w-0 shrink'] : 'px-1'}
        disabled={busy} onclick={()=>close ? close(()=>run(action)) : run(action)}>
        {#if action === actions.login}<SignInIcon/><span class="truncate">{$t('failure.login',{client})}</span>
        {:else if action === actions.model}<SwapIcon/><span class="truncate">{$t('failure.changeModel')}</span>
        {:else}<ArrowClockwiseIcon/>{$t('chat.resendFailed')}{/if}
      </Button>
    {/snippet}
    {#snippet sheet(close:(action:()=>void)=>void)}
      <div class="mx-2 mt-2 space-y-3 text-xs text-muted-foreground">
        <header class="flex flex-wrap items-center gap-1.5 text-13">
          <span class={failureDot}></span><strong class="text-sm text-foreground">{$t(local?'failure.messageNotSent':'failure.messageNotDelivered')}</strong>
          · {$t(`failure.${failure.category}`)} · {client} · <MessageTime value={entry.created_at} class="px-0"/>
        </header>
        {@render diagnostic()}
        {#if actions.primary}{@render action(actions.primary, close)}{/if}
        {#if actions.retry && actions.retry !== actions.primary}{@render action(actions.retry, close)}{/if}
        <div class="flex flex-wrap gap-2">{@render tools(close)}</div>
      </div>
    {/snippet}
    <Collapsible.Root bind:open class="mt-1.5 min-w-0 text-xs text-muted-foreground">
      <div role="status" aria-live="polite" class={['flex items-center gap-1.5 whitespace-nowrap',entry.kind==='user_input' && 'justify-end',mobile?'min-h-11':'min-h-6']}>
        {#if status.retrying}
          <SpinnerGapIcon class="size-3.5 animate-spin"/>{$t('failure.resending')}
        {:else}
          <span class={failureDot}></span>
          <span class="font-medium text-foreground/88 dark:text-foreground/78">{$t(local?'failure.notSent':'failure.notDelivered')}</span>
          {#if status.count > 1}<small class={failureCount}>×{status.count}</small>{/if}
          {#if reason}<span class="max-w-[400px] shrink-[100] truncate" title={failure.summary}>· {reason}</span>{/if}
          {#if actions.primary}{@render action(actions.primary)}{/if}
          {#if mobile}
            <Button variant="ghost" size="sm" class="h-11 min-w-11 gap-0 px-0" onclick={(event)=>{showAll = copied = false;onmenu(entry.id,event,sheet)}}>
              {$t('failure.details')}<CaretRightIcon/>
            </Button>
            {@render menu()}
          {:else}
            {#if actions.retry && actions.retry !== actions.primary}{@render action(actions.retry)}{/if}
            <Collapsible.Trigger class={buttonVariants({variant:'ghost',size:'xs',class:'px-1'})}>
              {$t(open?'interaction.collapse':'failure.details')}<CaretDownIcon class={open?'rotate-180':''}/>
            </Collapsible.Trigger>
          {/if}
        {/if}
      </div>
      {#if !mobile && open}
        <Collapsible.Content class="mt-1 ml-auto max-w-[600px] space-y-1.5 rounded-item bg-muted/62 px-3 py-2">
          <header class="flex flex-wrap items-center gap-2">
            <span class="mr-auto">{$t('failure.diagnostics')}</span>
            {@render tools(action=>action())}
          </header>
          {@render diagnostic()}
        </Collapsible.Content>
      {/if}
      {#if actionError}<p role="alert">{actionError}</p>{/if}
    </Collapsible.Root>
  {/snippet}
</BotRecovery>
