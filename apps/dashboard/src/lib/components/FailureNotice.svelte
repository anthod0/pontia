<script module lang="ts">
  import type { FailureInfo } from '../../api/types'
  export interface FailureDiagnostic extends FailureInfo {
    session_id?: string | null
    turn_id?: string | null
    event_type?: string
    time?: string | null
  }
</script>

<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import * as Collapsible from '$lib/components/ui/collapsible'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import MessageTime from './MessageTime.svelte'
  import ClientIcon from '../../components/chat/ClientIcon.svelte'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import SignInIcon from 'phosphor-svelte/lib/SignInIcon'
  import SwapIcon from 'phosphor-svelte/lib/SwapIcon'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import { copyText } from '$lib/copyText'

  let { failure, earlier = [], sessionId, turnId, eventType, time, client, clientType, clientKey, expanded = false, startup = false, onretry, onlogin, onmodel, modelActionLabel, onopensession }: {
    failure: FailureInfo
    earlier?: FailureDiagnostic[]
    sessionId?: string | null
    turnId?: string
    eventType?: string
    time?: string | null
    client?: string
    clientType?: string
    clientKey?: string | null
    expanded?: boolean
    startup?: boolean
    onretry?: () => Promise<void>
    onlogin?: () => Promise<void>
    onmodel?: () => void
    modelActionLabel?: string
    onopensession?: () => void
  } = $props()

  const latest = $derived({ ...failure, session_id: sessionId, turn_id: turnId, event_type: eventType, time })
  const runs = $derived.by(() => {
    const result: FailureDiagnostic[][] = []
    for (const item of [...earlier, latest]) {
      const last = result.at(-1)
      if (last && last[0].summary === item.summary && last[0].code === item.code) last.push(item)
      else result.push([item])
    }
    return result
  })
  const latestCount = $derived(runs[runs.length - 1].length)
  let open = $state(untrack(() => expanded))
  let pending = $state(false)
  let actionError = $state('')
  let copied = $state.raw<FailureDiagnostic>()
  const modelFailure = $derived(failure.category === 'model' || failure.category === 'quota')
  const retry = $derived(onretry && (startup || failure.retryable || !modelFailure) ? onretry : undefined)
  const login = $derived(failure.category === 'auth' ? onlogin : undefined)
  const model = $derived(modelFailure ? onmodel : undefined)
  const primary = $derived(startup && retry ? retry : login ?? model ?? retry)
  const buttonClass = 'h-[22px] gap-[3px] px-1.5 font-normal'
  async function run(action: () => void | Promise<void>) {
    if (pending) return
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
  async function copy() {
    const target = latest
    const diagnostics = [...earlier, target].map(item => ({ ...item, client }))
    if (await copyText(JSON.stringify(earlier.length ? diagnostics : diagnostics[0], null, 2))) copied = target
  }
</script>

{#snippet action(callback: () => void | Promise<void>, main: boolean)}
  <Button size="xs" variant="ghost" class={buttonClass + (main ? ' text-primary' : '')} disabled={pending} onclick={() => run(callback)}>
    {#if callback === login}<SignInIcon/>{$t('failure.login', { client: client ?? '' })}
    {:else if callback === model}<SwapIcon/>{modelActionLabel ?? $t('failure.modelAction')}
    {:else}<ArrowClockwiseIcon/>{$t('common.retry')}{/if}
  </Button>
{/snippet}

{#snippet actions()}
  {#each [login, model, retry] as callback}
    {#if callback && callback !== primary}{@render action(callback, false)}{/if}
  {/each}
  {#if onopensession}<Button size="xs" variant="ghost" class={buttonClass} onclick={onopensession}><ArrowSquareOutIcon/>{$t('failure.viewSession')}</Button>{/if}
  <Button size="xs" variant="ghost" class={buttonClass} onclick={copy}><CopyIcon/>{$t(copied === latest ? 'common.copied' : earlier.length ? 'failure.copyAll' : 'failure.copy')}</Button>
{/snippet}

{#snippet diagnostic(item: FailureDiagnostic)}
  {#if item.detail}<pre class="mt-1 max-h-[196px] overflow-auto whitespace-pre-wrap wrap-anywhere font-mono text-xs leading-[18px]">{item.detail}</pre>{/if}
  <dl class="mt-2 grid grid-cols-[auto_minmax(0,1fr)_auto_minmax(0,1fr)] gap-x-2 gap-y-0.5 text-[11px]">
    {#if earlier.length}
      <dt class="text-muted-foreground">{$t('failure.category')}</dt><dd>{$t(`failure.${item.category}`)}</dd>
    {/if}
    {#each [[$t('failure.code'), item.code], [$t('failure.event'), item.event_type], ['Session', item.session_id], ['Turn', item.turn_id]] as [label, value]}
      {#if value}<dt class="text-muted-foreground">{label}</dt><dd class="truncate font-mono" title={value}>{value}</dd>{/if}
    {/each}
  </dl>
{/snippet}

<div class="notice relative min-w-0 px-1" role={earlier.length ? 'group' : 'status'} aria-label={earlier.length ? $t('failure.round', {count: earlier.length + 1}) : undefined} class:open class:stack={earlier.length > 0}>
  <Collapsible.Root bind:open>
    <div class="flex items-start gap-2 text-sm leading-[22px]">
      <span class="dot mt-2"></span>
      <span class="min-w-0 wrap-anywhere">{failure.summary}{#if latestCount > 1}<small>×{latestCount}</small>{/if}</span>
    </div>
    <div class="ml-3.5 mt-px flex flex-wrap items-center gap-x-2.5 text-xs text-muted-foreground">
      <span class="inline-flex items-center gap-1.5">
        {$t(`failure.${failure.category}`)}
        {#if client} · <span class="inline-flex items-center gap-1">{#if clientType}<ClientIcon {clientType} {clientKey} class="size-3"/>{/if}{client}</span>{/if}
        {#if time} · <MessageTime value={time} class="px-0"/>{/if}
      </span>
      <span class="-ml-1.5 inline-flex items-center gap-0.5">
        {#if primary}{@render action(primary, true)}{/if}
        <Collapsible.Trigger class={buttonVariants({variant:'ghost', size:'xs', class:buttonClass + ' aria-expanded:bg-transparent'})}>
          {$t(open ? 'interaction.collapse' : earlier.length ? 'failure.more' : 'failure.details', {count: earlier.length})}<CaretDownIcon class={open ? 'rotate-180' : ''}/>
        </Collapsible.Trigger>
      </span>
    </div>
    <Collapsible.Content>
      {#if open}
        <div class="ml-3.5 pt-2 text-xs">
          <div class="flex min-h-[22px] flex-wrap items-center justify-between gap-x-2 text-muted-foreground">
            {#if earlier.length}
              {$t('failure.round', {count: earlier.length + 1})}
              <div class="flex flex-wrap">{@render actions()}</div>
            {:else}{$t('failure.raw')}{/if}
          </div>
          {#if earlier.length}
            <div class="-ml-3.5 mt-0.5">
              {#each runs as items, index}
                {@const item = items[items.length - 1]}
                <Collapsible.Root>
                  <Collapsible.Trigger class="group flex h-[30px] w-full items-center gap-2 text-left text-muted-foreground">
                    <span class="dot relative" class:older={index < runs.length - 1}></span>
                    <span class="flex min-w-0 flex-1 items-baseline text-[13px] group-aria-expanded:text-foreground">
                      <span class="truncate">{item.summary}</span>
                      {#if items.length > 1}<small>×{items.length}</small>{/if}
                    </span>
                    <span class="hidden font-mono text-[11px] sm:inline">{item.event_type ?? ''}</span>
                    {#if item.time}<span>{#if items.length > 1 && items[0].time}<MessageTime value={items[0].time}/>–{/if}<MessageTime value={item.time}/></span>{/if}
                    <CaretRightIcon class="size-3 group-aria-expanded:rotate-90"/>
                  </Collapsible.Trigger>
                  <Collapsible.Content class="pl-3.5 pb-2">
                    {#each items as occurrence}{@render diagnostic(occurrence)}{/each}
                  </Collapsible.Content>
                </Collapsible.Root>
              {/each}
            </div>
          {:else}
            {@render diagnostic(latest)}
            <div class="-ml-1.5 mt-1.5 flex flex-wrap text-muted-foreground">{@render actions()}</div>
          {/if}
        </div>
      {/if}
    </Collapsible.Content>
    {#if actionError}<p class="ml-3.5 text-xs" role="alert">{actionError}</p>{/if}
  </Collapsible.Root>
</div>

<style>
  .notice {
    --dot: color-mix(in srgb, var(--destructive) 70%, var(--muted-foreground));
    --rail: color-mix(in srgb, var(--muted-foreground) 28%, var(--border));
    color: color-mix(in srgb, var(--foreground) 88%, var(--muted-foreground));
  }
  :global(.dark) .notice {
    --dot: color-mix(in srgb, var(--destructive) 62%, var(--muted-foreground));
    --rail: color-mix(in srgb, var(--muted-foreground) 30%, var(--border));
    color: color-mix(in srgb, var(--foreground) 78%, var(--muted-foreground));
  }
  .dot { width: 6px; height: 6px; flex: none; border-radius: 50%; background: var(--dot); }
  .dot.older { border: 1px solid var(--muted-foreground); background: var(--background); }
  .stack::before, .open::before { content: ''; position: absolute; left: 6.5px; top: 18px; width: 1px; pointer-events: none; }
  .stack::before { height: 20px; background: linear-gradient(var(--rail), transparent); }
  .open::before { height: auto; bottom: 4px; background: var(--rail); }
  .open.stack::before { bottom: 15px; }
  small { margin-left: 6px; color: var(--muted-foreground); font: 12px var(--font-mono); white-space: nowrap; }
</style>
