<script lang="ts">
  import { untrack } from 'svelte'
  import { beforeNavigate, goto } from '$app/navigation'
  import { createQuery } from '@tanstack/svelte-query'
  import { toast } from 'svelte-sonner'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { Textarea } from '$lib/components/ui/textarea'
  import * as Alert from '$lib/components/ui/alert-dialog'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import Gauge from 'phosphor-svelte/lib/GaugeIcon'
  import Send from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import Check from 'phosphor-svelte/lib/CheckIcon'
  import Lightning from 'phosphor-svelte/lib/LightningIcon'
  import Hook from 'phosphor-svelte/lib/WebhooksLogoIcon'
  import WebhookUrl from './WebhookUrl.svelte'
  import WebhookFields from './WebhookFields.svelte'
  import type { Trigger, WebhookConfig } from '../../api/triggers'
  import { useDeviceRuntime } from '../../device/context'
  import {
    webhookInput,
    triggerError,
    initialInput,
    changedFields,
    selected,
    reading,
    matches,
    rule,
    duration,
    presets,
  } from './model'
  import { refresh, sendTest } from './queries'
  import Target from './Target.svelte'
  import Conditions from './Conditions.svelte'
  let { row, preset }: { row?: Trigger; preset?: string } = $props()
  const device = useDeviceRuntime()
  const mobile = $derived(isMobileShell())
  const stack = useMobileStack()
  const initial = untrack(() => initialInput(row, preset))
  const starter = untrack(() => presets.find((p) => p.name === preset))
  let draft = $state(structuredClone(initial))
  const existing = untrack(() => (row?.source_kind === 'webhook' ? row : undefined))
  let webhook = $state(!!existing)
  const original: WebhookConfig = existing?.source_config ?? {
    preset: 'generic',
    auth: { mode: 'hmac_sha256', secret_name: '' },
  }
  let config = $state(structuredClone(original))
  let cooldown = $state(existing?.cooldown_sec ?? 0)
  let adding = $state(false)
  let custom = $state(untrack(() => !!row))
  const c = $derived(draft.source_config)
  const name = $derived(
    custom
      ? draft.name
      : webhook
        ? config.preset === 'github'
          ? 'GitHub Webhook'
          : 'Webhook'
        : starter
          ? $t(`trigger.${starter.name}`)
          : rule(c, $t) + ' · ' + duration(c.sustain_sec, $t),
  )
  const valid = $derived(
    webhook
      ? !adding &&
          (config.auth.mode === 'none' || !!config.auth.secret_name.trim()) &&
          Number.isInteger(cooldown) &&
          cooldown >= 0 &&
          cooldown <= 86400
      : selected(c).length > 0 && selected(c).every((m) => c[m]! >= 1 && c[m]! <= 100),
  )
  let target = $state('')
  let busy = $state(false)
  let saved = $state(false)
  let error = $state<string>()
  let pending = $state<(() => void) | null>(null)
  const baseline = existing ? webhookInput(initial, original, existing.cooldown_sec) : initial
  const input = $derived(webhook ? webhookInput(draft, config, cooldown) : draft)
  const dirty = $derived(!saved && (adding || JSON.stringify(baseline) !== JSON.stringify(input)))
  const snapshot = createQuery(
    () => ({
      enabled: !webhook,
      queryKey: [device.id, 'load', c.disk_path],
      queryFn: ({ signal }) => device.api.loadSnapshot(c.disk_path, signal),
      refetchInterval: draft.poll_interval_sec * 1000,
    }),
    () => device.queryClient,
  )
  const sample = $derived(snapshot.data)
  const matched = $derived(sample && matches(c, sample))
  beforeNavigate((event) => {
    if (!dirty) return
    event.cancel()
    if (event.willUnload || !event.to) return
    const url = event.to.url
    if (mobile && event.type === 'popstate') {
      const delta = event.delta
      window.addEventListener('popstate', () => (pending = () => history.go(delta)), { once: true })
    } else pending = () => void goto(url, mobile ? { state: { mobileBack: true } } : {})
  })
  function discard() {
    const proceed = pending
    function leave() {
      pending = null
      saved = true
      proceed?.()
    }
    if (stack) stack.back(leave)
    else leave()
  }
  const back = () => navigate('/triggers', { id: row?.trigger_id })
  async function save(test: boolean) {
    busy = true
    error = undefined
    try {
      const body = { ...input, name: name.trim() }
      const result = row
        ? await device.api.updateTrigger(row.trigger_id, changedFields(baseline, body))
        : await device.api.createTrigger(body)
      saved = true
      toast.success($t(row ? 'trigger.saved' : 'trigger.created', { name: result.name }))
      device.queryClient.setQueryData([device.id, 'triggers', result.trigger_id], result)
      void refresh(device)
      await navigate('/triggers', { id: result.trigger_id }, { replaceState: true })
      if (test) await sendTest(device, result)
    } catch (e) {
      if (saved) toast.error(String(e))
      else error = triggerError(e, $t)
    } finally {
      busy = false
    }
  }
</script>

{#snippet heading(n: number, title: string, done = true)}
  <h2 class="flex items-center gap-2 text-base font-semibold">
    <span
      class={[
        'grid size-[22px] place-items-center rounded-full text-xs',
        done ? 'bg-primary text-primary-foreground' : 'border',
      ]}
    >
      {#if done}<Check weight="bold" />{:else}{n}{/if}
    </span>{title}
  </h2>
{/snippet}
{#snippet actions()}
  {@const disabled = busy || !valid || !target || !draft.delivery_target_id || !name.trim() || name.length > 120}
  {#if !mobile}<Button variant="outline" onclick={back}>{$t('common.cancel')}</Button>{/if}
  <Button class="max-md:h-11 max-md:flex-1" variant="outline" {disabled} onclick={() => save(true)}>
    <Send />{$t(row ? 'trigger.saveTest' : 'trigger.createTest')}
  </Button>
  <Button class="max-md:h-11 max-md:flex-1" {disabled} onclick={() => save(false)}>
    {$t(row ? 'common.save' : 'trigger.create')}
  </Button>
{/snippet}
<div class="@container pb-20">
  {#if !mobile}
    <header class="sticky top-0 z-10 mb-4 flex flex-wrap items-center justify-between gap-2 bg-surface py-3">
      <div>
        <button class="max-w-64 truncate text-muted-foreground" onclick={back}>
          ← {row?.name ?? $t('trigger.title')}
        </button>
        <h1 class="text-2xl font-semibold">{$t(row ? 'trigger.edit' : 'trigger.new')}</h1>
      </div>
      <div class="flex gap-2">{@render actions()}</div>
    </header>
  {/if}
  {#if error || (!webhook && snapshot.error)}<ErrorToast message={error ?? snapshot.error} />{/if}
  <div class="grid items-start gap-5 @min-[900px]:grid-cols-[minmax(0,1fr)_340px]">
    <div class="grid min-w-0 gap-4">
      <section class="grid gap-3 rounded-panel border bg-card p-4">
        {@render heading(1, $t('trigger.source'))}
        {#if row}
          <div class="flex items-center gap-2 font-medium">
            {#if webhook}<Hook size={22} />Webhook{:else}<Gauge size={22} />{$t('trigger.load')}{/if}
          </div>
        {:else}
          <div class="flex gap-2">
            {#each [false, true] as hook}
              <Button
                class="flex-1 max-md:h-11"
                variant={webhook === hook ? 'default' : 'outline'}
                aria-pressed={webhook === hook}
                disabled={busy}
                onclick={() => {
                  webhook = hook
                  adding = false
                  error = undefined
                }}
              >
                {#if hook}<Hook />Webhook{:else}<Gauge />{$t('trigger.load')}{/if}
              </Button>
            {/each}
          </div>
        {/if}
        <p class="text-sm text-muted-foreground">{$t(webhook ? 'hook.hint' : 'trigger.loadHint')}</p>
      </section>
      <section class="grid min-w-0 gap-3 rounded-panel border bg-card p-4">
        {@render heading(
          2,
          $t(webhook ? 'hook.setup' : 'trigger.condition'),
          valid,
        )}{#if webhook}<WebhookFields bind:config bind:cooldown bind:adding />{:else}<Conditions
            bind:draft
            {sample}
          />{/if}
      </section>
      <section class="grid min-w-0 gap-3 rounded-panel border bg-card p-4">
        {@render heading(3, $t('schedule.deliver'), !!target)}<Target
          {row}
          bind:target={draft}
          bind:label={target}
        />
      </section>
      <section class="grid min-w-0 gap-2 rounded-panel border bg-card p-4">
        {@render heading(4, $t('trigger.nameNote'), !!name.trim())}
        <label for="trigger-name">{$t('trigger.name')}</label><Input
          id="trigger-name"
          required
          maxlength={120}
          value={name}
          oninput={(e) => {
            custom = true
            draft.name = e.currentTarget.value
          }}
        />
        {#if !webhook}<small class="text-muted-foreground">{$t('trigger.nameHint')}</small>{/if}
        <label for="trigger-note">{$t('trigger.note')}</label><Textarea
          id="trigger-note"
          maxlength={1000}
          placeholder={webhook ? '' : $t('trigger.example')}
          value={draft.action_config.note ?? ''}
          oninput={(e) => (draft.action_config.note = e.currentTarget.value || null)}
        />
        <small class="text-muted-foreground">{$t('trigger.noteHint')}</small>
      </section>
    </div>
    <aside class="grid min-w-0 gap-3 wrap-anywhere @min-[900px]:sticky @min-[900px]:top-24">
      {#if webhook}
        <div class="grid gap-2 rounded-panel border bg-card p-4">
          {#if row?.webhook}<WebhookUrl id={row.trigger_id} info={row.webhook} />{:else}
            <strong class="flex items-center gap-2"><Hook />Webhook URL</strong>
            <p class="text-muted-foreground">{$t('hook.urlHint')}</p>{/if}
        </div>
      {:else}
        <div class="grid gap-3 rounded-panel border bg-card p-4">
          <h2 class="font-semibold">{$t('trigger.live')}</h2>
          <div class={['rounded-item p-3', matched ? 'bg-warning/10 text-warning-foreground' : 'bg-muted']}>
            {#if sample}<strong>{$t(matched ? 'trigger.yes' : 'trigger.no')}</strong>
              <p>
                {selected(c)
                  .map(
                    (m) => $t(`trigger.${m}`) + ' ' + Math.round(reading(sample, m, c.disk_path) ?? 0) + '%',
                  )
                  .join(' · ')}{matched ? ' · ' + duration(c.sustain_sec, $t) : ''}
              </p>{:else}—{/if}
          </div>
          <h3 class="font-medium">{$t('trigger.sample')}</h3>
          <div class="rounded-item border">
            <div class="flex items-center gap-1 border-b bg-muted p-2 text-xs">
              <Lightning />{$t('trigger.title')} → {target || '—'}
            </div>
            <div class="space-y-1 p-3">
              <strong>{name}</strong>
              <p>{rule(c, $t)}</p>
              <p>{sample?.hostname} · {duration(c.sustain_sec, $t)}</p>
              <p class="whitespace-pre-wrap">{draft.action_config.note}</p>
            </div>
          </div>
          <small class="text-muted-foreground">{$t('trigger.sampleHint')}</small>
        </div>
      {/if}
      <div class="rounded-panel border bg-card p-4">
        <strong class="flex items-center gap-2">
          <Send />{$t(row ? 'trigger.saveTest' : 'trigger.createTest')}
        </strong>
        <p class="mt-2 text-muted-foreground">
          {$t(webhook ? 'hook.test' : 'trigger.testHint', { target: target || '—' })}
        </p>
      </div>
    </aside>
  </div>
  {#if mobile}<div
      class="mobile-glass fixed inset-x-0 bottom-0 z-10 flex gap-2 border-t p-4 pb-[max(1rem,env(safe-area-inset-bottom))]"
    >
      {@render actions()}
    </div>{/if}
</div>
{#if mobile}
  <Sheet.Root
    open={!!pending}
    onOpenChange={(v) => {
      if (!v) pending = null
    }}
  >
    <BottomSheet dismiss={() => (pending = null)} showCloseButton={false}>
      <Sheet.Title>{$t('schedule.discard')}</Sheet.Title><Button
        class="mt-4 h-11"
        variant="destructive"
        onclick={discard}
      >
        {$t('schedule.discardChanges')}
      </Button><Button class="h-11" variant="ghost" onclick={() => (pending = null)}>
        {$t('schedule.keepEditing')}
      </Button>
    </BottomSheet>
  </Sheet.Root>
{:else}
  <Alert.Root
    open={!!pending}
    onOpenChange={(v) => {
      if (!v) pending = null
    }}
  >
    <Alert.Content>
      <Alert.Title>{$t('schedule.discard')}</Alert.Title><Alert.Footer>
        <Alert.Cancel>{$t('common.cancel')}</Alert.Cancel><Alert.Action variant="destructive" onclick={discard}>
          {$t('schedule.discardChanges')}
        </Alert.Action>
      </Alert.Footer>
    </Alert.Content>
  </Alert.Root>
{/if}
