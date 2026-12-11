<script lang="ts">
  import type { AgentClientDetailCache } from '../../features/settings/agentClientDetailCache'
  import { untrack, onMount, type Snippet } from 'svelte'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import { Button } from '$lib/components/ui/button'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import { Progress } from '$lib/components/ui/progress'
  import * as Item from '$lib/components/ui/item'
  import { t, currentLocale } from '$lib/i18n'
  import { formatDateTime, formatRelativeTime } from '$lib/format'
  import { useDeviceRuntime } from '../../device/context'
  import type { AgentClientQuota, AgentClientQuotaBalance, AgentClientView } from '../../api/types'

  let { cache, client, mobile, showSkeleton }: { cache: AgentClientDetailCache; client: AgentClientView; mobile: boolean; showSkeleton: boolean } =
    $props()
  const device = useDeviceRuntime()
  let quota = $state<AgentClientQuota | undefined>(untrack(() => cache.quota))
  let pending = $state(true)
  let failed = $state(false)
  let manual = $state(false)
  const errorDescription = $derived.by(() => {
    if (quota?.state === 'rate_limited') return 'clients.usage.rateLimited'
    if (/timed?\s*out|timeout/i.test(quota?.detail ?? '')) return 'clients.usage.timeout'
    return 'clients.usage.errorDetail'
  })
  let controller: AbortController
  let now = $state(Date.now())
  const available = $derived(quota?.state === 'available')
  const initialLoading = $derived(pending && (!quota || quota.state === 'unavailable' || quota.state === 'rate_limited'))
  const skeleton = $derived(
    client.client_type === 'codex'
      ? ['window', 'balance']
      : client.client_type === 'acp'
        ? ['group', 'window', 'window', 'group', 'window', 'window']
        : ['window', 'window'],
  )
  onMount(() => {
    void load(false)
    return () => controller.abort()
  })

  async function load(reload: boolean) {
    manual = reload
    controller?.abort()
    controller = new AbortController()
    const { signal } = controller
    pending = true
    failed = false
    try {
      const result = await device.api.getAgentClientQuota(client, { signal })
      if (signal.aborted) return
      const unavailable = result.state === 'rate_limited' || result.state === 'unavailable'
      if (!unavailable) cache.saveQuota(result)
      if (!unavailable || !available) quota = result
      failed = unavailable && !available
      now = Date.now()
    } catch {
      if (!signal.aborted) {
        failed = !available
      }
    } finally {
      if (!signal.aborted) pending = false
    }
  }

  $effect(() => {
    if (!available) return
    const timer = setInterval(() => (now = Date.now()), 30_000)
    return () => clearInterval(timer)
  })

  function countdown(at: string) {
    const minutes = Math.max(0, Math.ceil((Date.parse(at) - now) / 60_000))
    const hours = Math.floor(minutes / 60)
    const days = Math.floor(hours / 24)
    function unit(value: number, unit: string) {
      return new Intl.NumberFormat($currentLocale, { style: 'unit', unit, unitDisplay: 'short' }).format(value)
    }
    if (days) return [unit(days, 'day'), hours % 24 && unit(hours % 24, 'hour')].filter(Boolean).join(' ')
    if (hours) return [unit(hours, 'hour'), minutes % 60 && unit(minutes % 60, 'minute')].filter(Boolean).join(' ')
    return unit(minutes, 'minute')
  }

  function balanceValue(b: AgentClientQuotaBalance) {
    if (!b.enabled) return $t('clients.usage.disabled')
    if (b.unlimited) return $t('clients.usage.unlimited')
    const remaining = b.remaining ?? (b.limit !== undefined && b.used !== undefined ? b.limit - b.used : undefined)
    if (remaining !== undefined)
      return new Intl.NumberFormat(
        $currentLocale,
        b.currency ? { style: 'currency', currency: b.currency } : {},
      ).format(remaining)
    return b.remaining_percent !== undefined ? percentLeft(b.remaining_percent) : '—'
  }

  function groupTitle(group: string) {
    if (group === 'Gemini Models') return $t('clients.usage.gemini')
    if (group === 'Claude and GPT models') return $t('clients.usage.claudeGpt')
    return group
  }

  function balanceTitle(balance: AgentClientQuotaBalance) {
    if (balance.kind === 'prepaid' && balance.unit === 'credits') return $t('clients.usage.credits')
    if (balance.id === 'extra_usage') return $t('clients.usage.extra')
    if (balance.label === 'Individual spending limit') return $t('clients.usage.spendingLimit')
    return balance.label
  }

  function percentLeft(value: number) {
    return $t('clients.usage.remaining', {
      p: new Intl.NumberFormat($currentLocale, { style: 'percent' }).format(value / 100),
    })
  }
</script>

{#snippet placeholder(width: number, height = 12)}
  <Skeleton
    class="max-w-full bg-foreground/[0.06] motion-reduce:animate-none dark:bg-muted"
    style="width:{width}px;height:{height}px"
  />
{/snippet}

{#snippet row(title: Snippet, description: Snippet, value: Snippet, meter?: Snippet)}
  <div class={meter ? 'pt-2.5 pb-3' : 'flex min-h-14 flex-col justify-center py-2.5'}>
    <div class="flex items-center gap-3">
      <div class="min-w-0 flex-1 space-y-0.5">
        <div
          class="flex min-h-[1.375em] items-center text-sm leading-snug font-medium text-heading"
          class:text-15={mobile}
        >
          {@render title()}
        </div>
        <div
          class="flex min-h-[1.5em] items-center text-xs leading-normal text-muted-foreground"
          class:text-13={mobile}
        >
          {@render description()}
        </div>
      </div>
      <div class="shrink-0 text-13 font-medium text-heading tabular-nums" class:text-sm={mobile}>
        {@render value()}
      </div>
    </div>
    {#if meter}<div class="mt-2">{@render meter()}</div>{/if}
  </div>
{/snippet}

{#snippet separator()}<Item.Separator class="my-0 bg-foreground/6 dark:bg-foreground/7" />{/snippet}

{#if initialLoading ? showSkeleton || manual : available || failed}
  <section class="mt-7" aria-label={$t('clients.usage.title')} aria-busy={pending}>
    <div class="flex min-h-7 items-center justify-between gap-3" class:min-h-9={mobile}>
      <h3 class="text-xs font-medium text-muted-foreground" class:text-13={mobile}>{$t('clients.usage.title')}</h3>
      {#if available && quota}
        {@const at = quota.fetched_at ?? quota.checked_at}
        <div class="flex items-center gap-1 text-xs text-muted-foreground">
          <span title={formatDateTime(at, $currentLocale)}>
            {$t(quota.stale ? 'clients.usage.stale' : 'clients.usage.updated', {
              time: formatRelativeTime(at, $currentLocale, now),
            })}
          </span>
          <Button
            variant="ghost"
            size="icon-sm"
            class={['disabled:opacity-100', mobile ? '-mr-2 size-9' : '-mr-1.5 size-7']}
            aria-label={$t('clients.usage.refresh')}
            disabled={pending}
            onclick={() => load(true)}
          >
            <ArrowClockwiseIcon class={pending ? 'animate-spin motion-reduce:animate-none' : undefined} />
          </Button>
        </div>
      {/if}
    </div>
    {#if initialLoading}
      <div role="status" aria-label={$t('clients.usage.loading')}>
        {#each skeleton as kind, i (i)}
          {#if i && skeleton[i - 1] !== 'group'}{@render separator()}{/if}
          {#if kind === 'group'}
            <div class="flex h-8 items-end gap-2 pb-0.5">
              {@render placeholder(76, 10)}{@render placeholder(132, 10)}
            </div>
          {:else}
            {#snippet title()}{@render placeholder(kind === 'balance' ? 84 : i % 2 ? 32 : 40)}{/snippet}
            {#snippet description()}{@render placeholder(
                kind === 'balance' ? 176 : i % 2 ? 96 : 116,
                10,
              )}{/snippet}
            {#snippet value()}{@render placeholder(kind === 'balance' ? 52 : i % 2 ? 44 : 48)}{/snippet}
            {#snippet meter()}<Skeleton
                class="h-1.5 rounded-full bg-foreground/[0.06] motion-reduce:animate-none dark:bg-muted"
              />{/snippet}
            {@render row(title, description, value, kind === 'window' ? meter : undefined)}
          {/if}
        {/each}
      </div>
    {:else if failed}
      <Item.Root role="alert" class="min-h-14 flex-nowrap gap-3 rounded-none px-0 py-2.5">
        <Item.Content class="min-w-0 gap-0.5">
          <Item.Title class={mobile ? 'text-15 text-heading' : 'text-heading'}>
            {$t('clients.usage.error')}
          </Item.Title>
          <Item.Description class={mobile ? 'text-13' : 'text-xs'}>
            {$t(errorDescription, { client: client.name })}
          </Item.Description>
        </Item.Content>
        <Button variant="ghost" size="sm" class={mobile ? '-mr-3 h-9' : '-mr-2.5'} onclick={() => load(true)}>
          <ArrowClockwiseIcon data-icon="inline-start" />{$t('common.retry')}
        </Button>
      </Item.Root>
    {:else if quota}
      {#each quota.windows as w, i (w.id)}
        {#if i}{@render separator()}{/if}
        {@const group = w.group ?? w.scope}
        {#if group && group !== (quota.windows[i - 1]?.group ?? quota.windows[i - 1]?.scope)}
          <div class="pt-3.5 text-xs leading-[18px] font-medium text-muted-foreground">
            {groupTitle(group)}{#if w.group && w.scope}
              · {w.scope}{/if}
          </div>
        {/if}
        {@const name =
          w.window_seconds === 18000
            ? $t('clients.usage.fiveHours')
            : w.window_seconds === 604800
              ? $t('clients.usage.weekly')
              : w.label}
        {@const left = w.remaining_percent ?? (w.used_percent === undefined ? undefined : 100 - w.used_percent)}
        {@const low = w.severity === 'critical' || w.severity === 'warning'}
        {#snippet title()}{name}{/snippet}
        {#snippet description()}{#if w.resets_at}<span title={formatDateTime(w.resets_at, $currentLocale)}>
              {$t(left === 0 ? 'clients.usage.recovers' : 'clients.usage.resets', {
                time: countdown(w.resets_at),
              })}
            </span>{:else}{$t('clients.usage.noReset')}{/if}{/snippet}
        {#snippet value()}<span class:text-warning={low} class:text-destructive={w.severity === 'exhausted'}>
            {left === undefined ? '—' : left === 0 ? $t('clients.usage.exhausted') : percentLeft(left)}
          </span>{/snippet}
        {#snippet meter()}<Progress
            value={left}
            aria-label={name}
            class={low ? 'h-1.5 [&>div]:bg-warning' : 'h-1.5'}
          />{/snippet}
        {@render row(title, description, value, left !== undefined ? meter : undefined)}
      {/each}
      {#each quota.balances as b, i (b.id)}
        {#if i || quota.windows.length}{@render separator()}{/if}
        {#snippet title()}{balanceTitle(b)}{/snippet}
        {#snippet description()}{#if b.resets_at}{$t('clients.usage.resets', {
              time: countdown(b.resets_at),
            })}{:else if b.kind === 'prepaid' && b.unit === 'credits'}{$t(
              'clients.usage.creditsDetail',
            )}{/if}{/snippet}
        {#snippet value()}{balanceValue(b)}{/snippet}
        {@render row(title, description, value)}
      {/each}
    {/if}
  </section>
{/if}
