<script lang="ts">
  import { untrack } from 'svelte'
  import { githubReturn, githubKey } from '../features/triggers/github'
  import { page } from '$app/state'
  import { createQuery } from '@tanstack/svelte-query'
  import Plus from 'phosphor-svelte/lib/PlusIcon'
  import Lightning from 'phosphor-svelte/lib/LightningIcon'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import { useDeviceRuntime } from '../device/context'
  import { githubApps, triggerList } from '../features/triggers/queries'
  import { presets, metrics, duration } from '../features/triggers/model'
  import { icons } from '../features/triggers/icons'
  import Meter from '../features/triggers/Meter.svelte'
  import MobileAction from '../features/triggers/MobileAction.svelte'
  import TriggerForm from '../features/triggers/TriggerForm.svelte'
  import TriggerRow from '../features/triggers/TriggerRow.svelte'
  let { creating = false }: { creating?: boolean } = $props()

  const device = useDeviceRuntime()
  const returned = untrack(() => (creating ? githubReturn(githubKey(device.id)) : undefined))
  const id = $derived(returned?.draft?.edit ?? page.url.searchParams.get('id'))
  const list = triggerList(device)
  const rows = $derived(list.data ?? [])
  const detail = createQuery(
    () => ({
      queryKey: [device.id, 'triggers', id],
      enabled: !!id,
      queryFn: ({ signal }) => device.api.getTrigger(id!, signal),
      refetchInterval: (q) => (q.state.data?.poll_interval_sec ?? 15) * 1000,
    }),
    () => device.queryClient,
  )
  const apps = githubApps(
    device,
    () =>
      !creating &&
      (id ? detail.data?.source_kind === 'github' : rows.some((r) => r.source_kind === 'github')),
  )
  const snapshot = createQuery(
    () => ({
      queryKey: [device.id, 'load', '/'],
      enabled: !id && !creating,
      queryFn: ({ signal }) => device.api.loadSnapshot('/', signal),
      refetchInterval: 15000,
    }),
    () => device.queryClient,
  )
  const filters = ['all', 'enabled', 'disabled'] as const
  let filter = $state<(typeof filters)[number]>('all')
  const filtered = (f: typeof filter) => rows.filter((r) => f === 'all' || r.enabled === (f === 'enabled'))
  const add = () => navigate('/triggers/new')
</script>

<section class="mx-auto w-full max-w-[1040px] py-3 text-sm md:py-6">
  {#if creating && !returned?.draft?.edit}
    <TriggerForm {returned} preset={page.url.searchParams.get('preset') ?? undefined} />
  {:else if id}
    {#key id}
      {#if detail.data}
        {#if returned || page.url.searchParams.has('edit')}<TriggerForm {returned} row={detail.data} />
        {:else}<TriggerRow apps={apps.data} row={detail.data} detail />{/if}
      {:else if detail.error}<Button variant="outline" onclick={() => navigate('/triggers')}>
          ← {$t('trigger.title')}
        </Button><ErrorToast message={detail.error} retry={() => detail.refetch()} />
        <p>{$t('trigger.missing')}</p>
      {:else}<LoadingRows />{/if}
    {/key}
  {:else}
    {#if isMobileShell()}<MobileAction onclick={add} />{/if}
    {#if list.isPending}<LoadingRows trailing />
    {:else if list.error}<ErrorToast message={list.error} retry={() => list.refetch()} />
    {:else if !rows.length}
      <div class="mx-auto grid max-w-md justify-items-center gap-4 py-12 text-center">
        <span class="rounded-panel bg-selected p-4 text-primary"><Lightning size={28} /></span>
        <h1 class="text-xl font-semibold">{$t('trigger.empty')}</h1>
        <p class="text-muted-foreground">{$t('trigger.emptyHint')}</p>
        <Button onclick={add}><Plus />{$t('trigger.new')}</Button>
        <h2 class="mt-6 justify-self-start font-medium">{$t('trigger.starters')}</h2>
        <div class="w-full divide-y divide-border/70 border-y border-border/70">
          {#each presets as p}
            {@const Icon = icons[p.metric]}
            <button
              class="flex w-full items-center gap-3 p-4 text-left hover:bg-muted"
              onclick={() => navigate('/triggers/new', { preset: p.name })}
            >
              <Icon size={22} /><span>
                {$t(`trigger.${p.name}`)}<small class="block text-muted-foreground">
                  {$t(`trigger.${p.metric}`)} ≥ {p.threshold}% · {duration(p.sustain, $t)} · {$t(
                    'trigger.cooldown',
                  )}
                  {duration(p.cooldown, $t)}
                </small>
              </span><Caret class="ml-auto" />
            </button>
          {/each}
        </div>
      </div>
    {:else}
      <div class="hidden items-center justify-between md:flex">
        <h1 class="text-2xl font-semibold">{$t('trigger.title')}</h1>
        <Button onclick={add}><Plus />{$t('trigger.new')}</Button>
      </div>
      <p class="mt-1 text-muted-foreground">{$t('trigger.intro')}</p>
      <div
        class="mt-4 mb-2 flex flex-col-reverse gap-3 md:flex-row md:flex-wrap md:items-end md:justify-between md:border-b"
      >
        <div class="flex gap-5 border-b md:border-0">
          {#each filters as f}<button
              class="border-b-2 py-3"
              class:border-transparent={filter !== f}
              class:text-muted-foreground={filter !== f}
              aria-pressed={filter === f}
              onclick={() => (filter = f)}
            >
              {$t(`schedule.${f}`)} <small>{filtered(f).length}</small>
            </button>{/each}
        </div>
        <div class="grid grid-cols-3 items-center gap-2 md:flex">
          <small class="hidden text-muted-foreground md:block">
            {snapshot.data?.hostname ?? ''}
          </small>{#each metrics as metric}<Meter compact {metric} sample={snapshot.data} />{/each}
        </div>
      </div>
      {#if snapshot.error}<ErrorToast message={snapshot.error} retry={() => snapshot.refetch()} />{/if}
      {#each filtered(filter) as row (row.trigger_id)}<TriggerRow
          apps={apps.data}
          {row}
          sample={snapshot.data}
        />{:else}<p class="py-8 text-center text-muted-foreground">
          {$t('trigger.empty')}
        </p>{/each}
    {/if}
  {/if}
</section>
