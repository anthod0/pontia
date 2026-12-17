<script lang="ts">
  import GithubFields from './GithubFields.svelte'
  import { githubKey, type githubReturn } from './github'
  import { untrack } from 'svelte'
  import { beforeNavigate, goto } from '$app/navigation'
  import { createQuery } from '@tanstack/svelte-query'
  import { toast } from 'svelte-sonner'
  import { t, currentLocale } from '$lib/i18n'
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
  import { sourceFor, type Kind } from './catalog'
  import Send from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import Check from 'phosphor-svelte/lib/CheckIcon'
  import Lightning from 'phosphor-svelte/lib/LightningIcon'
  import Hook from 'phosphor-svelte/lib/WebhooksLogoIcon'
  import WebhookUrl from './WebhookUrl.svelte'
  import SecretFields from './SecretFields.svelte'
  import WebhookFields from './WebhookFields.svelte'
  import type { Trigger, WebhookConfig } from '../../api/triggers'
  import { useDeviceRuntime } from '../../device/context'
  import {
    githubInput,
    githubSummary,
    destination,
    webhookInput,
    triggerError,
    initialInput,
    presets,
    metrics,
    changedFields,
    selected,
    reading,
    matches,
    rule,
    duration,
    date,
  } from './model'
  import { refresh, sendTest } from './queries'
  import Target from './Target.svelte'
  import Conditions from './Conditions.svelte'
  let {
    row,
    kind,
    returned,
    origin,
  }: {
    origin?: App.PageState['triggerOrigin']
    returned?: ReturnType<typeof githubReturn>
    row?: Trigger
    kind?: Kind
  } = $props()
  const device = useDeviceRuntime()
  const mobile = $derived(isMobileShell())
  const stack = useMobileStack()
  const source = $derived(sourceFor(row?.source_kind ?? kind!, $t))
  const initial = untrack(() => {
    const input = initialInput(row)
    if (origin) {
      input.delivery_target_id = origin.bot_id
      input.delivery_topic_id = origin.topic_id ?? null
    }
    return input
  })
  const restored = untrack(() => returned?.draft)
  const previous = untrack(() => (row?.source_kind === 'github' ? row : undefined))
  const originalGithub = previous?.source_config ?? {
    app_id: '',
    events: [],
  }
  const github = $derived(source.kind === 'github')
  let gh = $state(structuredClone(restored?.input.source_config ?? originalGithub))
  let ghCooldown = $state(restored?.input.cooldown_sec ?? previous?.cooldown_sec ?? 0)
  let ready = $state(false)
  let leaving = false
  let draft = $state(
    structuredClone(
      restored
        ? {
            ...initial,
            ...destination(restored.input),
            name: restored.input.name,
            action_config: restored.input.action_config,
          }
        : initial,
    ),
  )
  function depart(go: () => void) {
    sessionStorage.setItem(
      githubKey(device.id),
      JSON.stringify({ input: githubInput(draft, gh, ghCooldown), edit: row?.trigger_id, custom, origin }),
    )
    leaving = true
    try {
      go()
    } catch (e) {
      leaving = false
      throw e
    }
  }
  const load = $derived(source.kind === 'system_load')
  const x = $derived(source.kind === 'x_stream')
  const existingX = untrack(() => row?.source_kind === 'x_stream' ? row : undefined)
  const originalX = existingX?.source_config ?? { secret_name: '', rule: '' }
  let xConfig = $state(structuredClone(originalX))
  let xCooldown = $state(existingX?.cooldown_sec ?? 0)
  function xInput(base: typeof initial, source_config: typeof originalX, cooldown_sec: number) {
    return {
      ...destination(base),
      name: base.name,
      action_config: base.action_config,
      source_kind: 'x_stream' as const,
      source_config,
      cooldown_sec,
    }
  }
  const existing = untrack(() => (row?.source_kind === 'webhook' ? row : undefined))
  const webhook = $derived(source.kind === 'webhook')
  const original: WebhookConfig = existing?.source_config ?? {
    preset: 'generic',
    auth: { mode: 'hmac_sha256', secret_name: '' },
  }
  let config = $state(structuredClone(original))
  const cooldown = existing?.cooldown_sec ?? 0
  let adding = $state(false)
  let custom = $state(restored?.custom ?? untrack(() => !!row))
  const c = $derived(draft.source_config)
  function presetName(title: string) {
    if (!custom || !draft.name) {
      draft.name = title
      custom = false
    }
  }
  const name = $derived(
    custom || draft.name
      ? draft.name
      : github
        ? [$t('github.name'), githubSummary(gh)].filter(Boolean).join(' · ').slice(0, 120)
        : x ? 'X' : webhook ? 'Webhook' : rule(c, $t) + ' · ' + duration(c.sustain_sec, $t),
  )
  const xPresets = [
    { name: 'xMention', rule: '"Pontia" -is:retweet' },
    { name: 'xAccount', rule: 'from:github -is:retweet' },
  ] as const
  function applyLoadPreset(preset: typeof presets[number]) {
    for (const metric of metrics) c[metric] = metric === preset.metric ? preset.threshold : null
    c.sustain_sec = preset.sustain
    draft.cooldown_sec = preset.cooldown
    presetName($t(`trigger.${preset.name}`))
  }
  const xValid = $derived(
    !adding && !!xConfig.secret_name.trim() && !!xConfig.rule.trim() &&
      Number.isInteger(xCooldown) && xCooldown >= 0 && xCooldown <= 86400,
  )
  const valid = $derived(
    github
      ? ready && gh.events.length > 0 && Number.isInteger(ghCooldown) && ghCooldown >= 0
      : x ? xValid : webhook
        ? !adding &&
          !!config.auth.secret_name.trim() &&
          (config.auth.mode !== 'hmac_sha256' ||
            config.auth.header === undefined ||
            !!config.auth.header.trim())
        : selected(c).length > 0 && selected(c).every((m) => c[m]! >= 1 && c[m]! <= 100),
  )
  let target = $state('')
  let busy = $state(false)
  let saved = $state(false)
  let error = $state<string>()
  let pending = $state<(() => void) | null>(null)
  const baseline = untrack(() =>
    github
      ? githubInput(initial, originalGithub, previous?.cooldown_sec ?? 0)
      : x ? xInput(initial, originalX, existingX?.cooldown_sec ?? 0) : webhook
        ? webhookInput(initial, original, cooldown)
        : initial,
  )
  const input = $derived(
    github
      ? githubInput(draft, gh, ghCooldown)
      : x
        ? xInput(draft, xConfig, xCooldown)
        : webhook
          ? webhookInput(draft, config, cooldown)
          : draft,
  )
  const dirty = $derived(!saved && (adding || JSON.stringify(baseline) !== JSON.stringify(input)))
  const snapshot = createQuery(
    () => ({
      enabled: load,
      queryKey: [device.id, 'load', c.disk_path],
      queryFn: ({ signal }) => device.api.loadSnapshot(c.disk_path, signal),
      refetchInterval: draft.poll_interval_sec * 1000,
    }),
    () => device.queryClient,
  )
  const probe = createQuery(
    () => ({
      enabled: webhook && !row,
      queryKey: [device.id, 'webhookReadiness'],
      queryFn: ({ signal }) => device.api.webhookReadiness(signal),
    }),
    () => device.queryClient,
  )
  const sample = $derived(snapshot.data)
  const received = $derived(row?.webhook?.last_received_at ?? (github || x ? row?.last_triggered_at : null))
  const matched = $derived(sample && matches(c, sample))
  beforeNavigate((event) => {
    if (leaving || !dirty) return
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
  const back = () => (row ? navigate('/triggers', { id: row.trigger_id }) : navigate('/triggers/new'))
  async function save(test: boolean) {
    busy = true
    error = undefined
    try {
      const body = { ...input, name: name.trim() }
      const result = row
        ? await device.api.updateTrigger(row.trigger_id, changedFields(baseline, body))
        : await device.api.createTrigger({ ...body, notify_target: origin })
      saved = true
      toast.success($t(row ? 'trigger.saved' : 'trigger.created', { name: result.name }))
      device.queryClient.setQueryData([device.id, 'triggers', result.trigger_id], result)
      void refresh(device)
      await navigate('/triggers', row ? { id: result.trigger_id } : { created: result.trigger_id }, {
        replaceState: true,
      })
      if (test) await sendTest(device, result)
    } catch (e) {
      if (saved) toast.error(String(e))
      else error = triggerError(e, $t)
    } finally {
      busy = false
    }
  }
</script>

{#snippet heading(n: number, title: string, done: boolean)}
  <h2 class="flex items-center gap-2.5 text-base font-semibold text-heading">
    <span
      class={['grid w-[18px] place-items-center text-sm', done ? 'text-primary' : 'text-muted-foreground']}
    >
      {#if done}<Check weight="bold" />{:else}{n}{/if}
    </span>{title}
  </h2>
{/snippet}
{#snippet actions()}
  {@const disabled =
    busy || !valid || !target || !draft.delivery_target_id || !name.trim() || name.length > 120}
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
          ← {row?.name ?? $t('trigger.chooseSource')}
        </button>
        <h1 class="text-2xl font-semibold">
          {$t(row ? 'trigger.edit' : 'trigger.new')}{#if !row}
            · {source.title}{/if}
        </h1>
      </div>
      <div class="flex gap-2">{@render actions()}</div>
    </header>
  {/if}
  {#if error || (load && snapshot.error)}<ErrorToast message={error ?? snapshot.error} />{/if}
  <div class="grid items-start gap-x-8 @min-[900px]:grid-cols-[minmax(0,1fr)_300px]">
    <div class="min-w-0">
      <section class="grid min-w-0 gap-4 border-t py-7 first:border-0 first:pt-3">
        {@render heading(
          1,
          $t(x ? 'trigger.xSetup' : github ? 'github.setup' : webhook ? 'hook.setup' : 'trigger.condition'),
          github ? ready : valid,
        )}
        <div class="grid min-w-0 gap-[18px] md:pl-7">
          {#if !row && (load || x)}
            <fieldset>
              <legend class="mb-2 font-medium text-heading">{$t('trigger.presets')}</legend>
              <div class="flex flex-wrap gap-2">
                {#if load}
                  {#each presets as preset}
                    <Button size="sm" variant="outline" onclick={() => applyLoadPreset(preset)}>
                      {$t(`trigger.${preset.name}`)}
                    </Button>
                  {/each}
                {:else}
                  {#each xPresets as preset}
                    {@const title = $t(`trigger.${preset.name}`)}
                    <Button
                      size="sm"
                      variant="outline"
                      onclick={() => {
                        xConfig.rule = preset.rule
                        presetName(title)
                      }}
                    >
                      {title}
                    </Button>
                  {/each}
                {/if}
              </div>
            </fieldset>
          {/if}
          {#if github}<GithubFields
              bind:config={gh}
              bind:cooldown={ghCooldown}
              bind:ready
              {depart}
              {returned}
              ondefault={(id) => {
                if (!previous && !originalGithub.app_id) originalGithub.app_id = id
              }}
              onpreset={presetName}
            >
              {#snippet eventsHeading()}
                <div class="mt-3 border-t pt-7 md:-ml-7">
                  {@render heading(2, $t('trigger.events'), valid)}
                </div>
              {/snippet}
            </GithubFields> {:else if x}
              <SecretFields bearer bind:secret={xConfig.secret_name} bind:adding />
              <label class="grid gap-1.5">{$t('trigger.xRule')}
                <Input placeholder="from:username -is:retweet" bind:value={xConfig.rule} />
                <small class="text-muted-foreground">from:username -is:retweet · "pontia" lang:en</small>
              </label>
              <label class="grid gap-1.5">{$t('github.cooldown')}<Input type="number" min="0" max="86400" bind:value={xCooldown} /></label>
              {:else if webhook}<WebhookFields bind:config bind:adding />{:else}<Conditions
              bind:draft
              {sample}
            />{/if}
        </div>
      </section>
      <section class="grid min-w-0 gap-4 border-t py-7 first:border-0 first:pt-3">
        {@render heading(github ? 3 : 2, $t('schedule.deliver'), !!target)}
        <div class="grid min-w-0 gap-[18px] md:pl-7">
          <Target {row} bind:target={draft} bind:label={target} />
        </div>
      </section>
      <section class="grid min-w-0 gap-4 border-t py-7 first:border-0 first:pt-3">
        {@render heading(github ? 4 : 3, $t('trigger.nameNote'), !!name.trim())}
        <div class="grid min-w-0 gap-[18px] md:pl-7">
          <div class="grid gap-1.5">
            <label class="font-medium text-heading" for="trigger-name">{$t('trigger.name')}</label><Input
              id="trigger-name"
              required
              maxlength={120}
              value={name}
              oninput={(e) => {
                custom = true
                draft.name = e.currentTarget.value
              }}
            />
            {#if load}<small class="text-muted-foreground">
                {$t('trigger.nameHint')}
              </small>{/if}
          </div>
          <div class="grid gap-1.5">
            <label class="font-medium text-heading" for="trigger-note">
              {$t('trigger.note')}
              <small class="font-normal text-muted-foreground">{$t('trigger.optional')}</small>
            </label><Textarea
              id="trigger-note"
              maxlength={1000}
              placeholder={!load ? '' : $t('trigger.example')}
              value={draft.action_config.note ?? ''}
              oninput={(e) => (draft.action_config.note = e.currentTarget.value || null)}
            />
            <small class="text-muted-foreground">{$t('trigger.noteHint')}</small>
          </div>
        </div>
      </section>
    </div>
    <aside
      class="grid min-w-0 gap-[22px] border-t pt-[22px] text-13 wrap-anywhere @min-[900px]:border-t-0 @min-[900px]:border-l @min-[900px]:pl-6 @min-[900px]:pt-0 @min-[900px]:sticky @min-[900px]:top-24"
    >
      {#if webhook}
        <div class="grid gap-2">
          {#if row?.webhook}<WebhookUrl id={row.trigger_id} info={row.webhook} />{:else}
            <strong class="flex items-center gap-2"><Hook />Webhook URL</strong>
            <p class="text-muted-foreground">
              {$t(probe.data?.remote_ready === false ? 'hook.remote' : 'hook.urlHint')}
            </p>{/if}
        </div>
      {/if}
      {#if !load}
        <div class="grid gap-2">
          <h2 class="font-semibold">{$t('trigger.status')}</h2>
          <p class="text-muted-foreground">
            {received
              ? $t(github || x ? 'trigger.last' : 'hook.received') + ' · ' + date(received, $currentLocale)
              : row
                ? $t('trigger.waiting')
                : $t('trigger.afterCreate')}
          </p>
          <h3 class="mt-2 font-medium">{$t('trigger.sample')}</h3>
          <div class="space-y-1 border-l-2 pl-3">
            <div class="text-xs text-muted-foreground">{source.title} → {target || '—'}</div>
            <strong>{name}</strong>
            <p>{github ? githubSummary(gh) : source.hint}</p>
            <p class="whitespace-pre-wrap">{draft.action_config.note}</p>
          </div>
          <small class="text-muted-foreground">{$t('trigger.sampleHint')}</small>
        </div>
      {:else}
        <div class="grid gap-3">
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
          <div class="border-l-2 pl-3">
            <div class="flex items-center gap-1 text-muted-foreground text-xs">
              <Lightning />{$t('trigger.title')} → {target || '—'}
            </div>
            <div class="space-y-1 pt-2">
              <strong>{name}</strong>
              <p>{rule(c, $t)}</p>
              <p>{sample?.hostname} · {duration(c.sustain_sec, $t)}</p>
              <p class="whitespace-pre-wrap">{draft.action_config.note}</p>
            </div>
          </div>
          <small class="text-muted-foreground">{$t('trigger.sampleHint')}</small>
        </div>
      {/if}
      <div>
        <strong class="flex items-center gap-2">
          <Send />{$t(row ? 'trigger.saveTest' : 'trigger.createTest')}
        </strong>
        <p class="mt-2 text-muted-foreground">
          {$t(x ? 'trigger.xTest' : github || webhook ? 'hook.test' : 'trigger.testHint', { target: target || '—' })}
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
        <Alert.Cancel>{$t('common.cancel')}</Alert.Cancel><Alert.Action
          variant="destructive"
          onclick={discard}
        >
          {$t('schedule.discardChanges')}
        </Alert.Action>
      </Alert.Footer>
    </Alert.Content>
  </Alert.Root>
{/if}
