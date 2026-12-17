<script lang="ts">
  import { beforeNavigate, goto } from '$app/navigation'
  import { toast } from 'svelte-sonner'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { Button } from '$lib/components/ui/button'
  import * as Alert from '$lib/components/ui/alert-dialog'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { sourceFor } from './catalog'
  import Send from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import Check from 'phosphor-svelte/lib/CheckIcon'
  import { useDeviceRuntime } from '../../device/context'
  import { refresh, sendTest } from './queries'
  import Target from './Target.svelte'
  import type { Snippet } from 'svelte'
  import type { Trigger, TriggerInput } from '../../api/triggers'
  import { changedFields, missingSigningSecret, triggerError } from './model'
  import TriggerAction from './TriggerAction.svelte'
  let {
    row,
    origin,
    draft = $bindable(),
    baseline,
    valid,
    custom = $bindable(),
    fallback,
    adding = false,
    leaving = false,
    setupTitle,
    ready,
    deliveryStep = 2,
    children,
    preview,
    testHint,
    sourceError,
    nameHint,
    example,
  }: {
    row?: Trigger
    origin?: App.PageState['triggerOrigin']
    draft: TriggerInput
    baseline: TriggerInput
    valid: boolean
    custom: boolean
    fallback: string
    adding?: boolean
    leaving?: boolean
    setupTitle: string
    ready?: boolean
    deliveryStep?: number
    children: Snippet<[(title: string) => void]>
    preview: Snippet<[string, string]>
    testHint: (target: string) => string
    sourceError?: Error | null
    nameHint?: string
    example?: string
  } = $props()
  function presetName(title: string) {
    if (!custom || !draft.name) {
      draft.name = title
      custom = false
    }
  }
  const name = $derived(custom || draft.name ? draft.name : fallback)
  const source = $derived(sourceFor(draft.source_kind, $t))
  const device = useDeviceRuntime()
  const mobile = $derived(isMobileShell())
  const stack = useMobileStack()
  let target = $state('')
  let busy = $state(false)
  let saved = $state(false)
  let error = $state<string>()
  let pending = $state<(() => void) | null>(null)
  const missingSecret = $derived(missingSigningSecret(draft))
  const dirty = $derived(!saved && (adding || JSON.stringify(baseline) !== JSON.stringify(draft)))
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
      const body = { ...draft, name: name.trim() }
      const result = row
        ? await device.api.updateTrigger(row.trigger_id, changedFields(baseline, body))
        : await device.api.createTrigger({ ...body, ...(missingSecret && { disabled: true }), notify_target: origin })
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
    busy || !valid || (row && missingSecret) || !target || !draft.delivery_target_id || !name.trim() || name.length > 120}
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
  {#if error || sourceError}<ErrorToast message={error ?? sourceError} />{/if}
  <div class="grid items-start gap-x-8 @min-[900px]:grid-cols-[minmax(0,1fr)_300px]">
    <div class="min-w-0">
      <section class="grid min-w-0 gap-4 border-t py-7 first:border-0 first:pt-3">
        {@render heading(1, setupTitle, ready ?? (valid && !missingSecret))}
        <div class="grid min-w-0 gap-[18px] md:pl-7">
          {@render children(presetName)}
        </div>
      </section>
      <section class="grid min-w-0 gap-4 border-t py-7 first:border-0 first:pt-3">
        {@render heading(deliveryStep, $t('schedule.deliver'), !!target)}
        <div class="grid min-w-0 gap-[18px] md:pl-7">
          <Target {row} bind:target={draft} bind:label={target} />
        </div>
      </section>
      <section class="grid min-w-0 gap-4 border-t py-7 first:border-0 first:pt-3">
        {@render heading(deliveryStep + 1, $t('trigger.nameNote'), !!name.trim())}
        <div class="grid min-w-0 gap-[18px] md:pl-7">
          <TriggerAction bind:draft bind:custom {name} {nameHint} {example} />
        </div>
      </section>
    </div>
    <aside
      class="grid min-w-0 gap-[22px] border-t pt-[22px] text-13 wrap-anywhere @min-[900px]:border-t-0 @min-[900px]:border-l @min-[900px]:pl-6 @min-[900px]:pt-0 @min-[900px]:sticky @min-[900px]:top-24"
    >
      {@render preview(target, name)}
      <div>
        <strong class="flex items-center gap-2">
          <Send />{$t(row ? 'trigger.saveTest' : 'trigger.createTest')}
        </strong>
        <p class="mt-2 text-muted-foreground">
          {testHint(target || '—')}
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
