<script lang="ts">
  import { replaceState } from '$app/navigation'
  import { untrack, onMount } from 'svelte'
  import { githubReturn, githubKey } from '../features/triggers/github'
  import { page } from '$app/state'
  import { createQuery } from '@tanstack/svelte-query'
  import Plus from 'phosphor-svelte/lib/PlusIcon'
  import * as Item from '$lib/components/ui/item'
  import TriggerCatalog from '../features/triggers/TriggerCatalog.svelte'
  import { sources } from '../features/triggers/catalog'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import { useDeviceRuntime } from '../device/context'
  import { githubApps, triggerList } from '../features/triggers/queries'
  import MobileAction from '../features/triggers/MobileAction.svelte'
  import TriggerForm from '../features/triggers/TriggerForm.svelte'
  import TriggerRow from '../features/triggers/TriggerRow.svelte'
  let { creating = false }: { creating?: boolean } = $props()

  const device = useDeviceRuntime()
  let created = $state<string | null>(null)
  onMount(() => {
    created = page.url.searchParams.get('created')
    if (!created) return
    const url = new URL(page.url)
    url.searchParams.delete('created')
    replaceState(url, page.state)
    const timer = setTimeout(() => (created = null), 2500)
    return () => clearTimeout(timer)
  })
  const initialUrl = untrack(() => page.url)
  const callback = untrack(() => (creating ? githubReturn(githubKey(device.id)) : undefined))
  const returned = $derived(page.url === initialUrl ? callback : undefined)
  const id = $derived(returned?.draft?.edit ?? page.url.searchParams.get('id'))
  const list = triggerList(device)
  const botId = $derived(page.url.searchParams.get('bot'))
  const rows = $derived((list.data ?? []).filter(row => !botId || (row.delivery_target_kind === 'bot' && row.delivery_target_id === botId)))
  const detail = createQuery(
    () => ({
      queryKey: [device.id, 'triggers', id],
      enabled: !!id,
      queryFn: ({ signal }) => device.api.getTrigger(id!, signal),
      refetchInterval: (q) => (q.state.data?.poll_interval_sec ?? 15) * 1000,
    }),
    () => device.queryClient,
  )
  const app = $derived(
    creating ? sources.find((s) => s.name === page.url.searchParams.get('app')) : undefined,
  )
  const apps = githubApps(device, () => (id ? detail.data?.source_kind === 'github' : !app))
  const filters = ['all', 'enabled', 'disabled'] as const
  let filter = $state<(typeof filters)[number]>('all')
  const filtered = (f: typeof filter) => rows.filter((r) => f === 'all' || r.enabled === (f === 'enabled'))
  const add = () => navigate('/triggers/new')
</script>

<section class="mx-auto w-full max-w-[1040px] py-3 text-sm md:py-6">
  {#if botId && !page.url.searchParams.has('id')}
    <button class="mb-2 rounded-chip border px-3 py-1 text-xs hover:bg-muted" onclick={()=>navigate('/triggers')}>{$t('bots.title')} · {botId} ×</button>
  {/if}
  {#if creating && !returned?.draft?.edit && (app || returned)}
    {#key page.url.search}
      <TriggerForm
        {returned}
        origin={returned ? returned.draft?.origin : page.state.triggerOrigin}
        kind={returned ? 'github' : app?.kind}
      />
    {/key}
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
    {#if !creating && isMobileShell()}<MobileAction onclick={add} />{/if}
    {#if creating}
      <div class="mb-6 hidden md:block">
        <button class="mb-2 text-muted-foreground" onclick={() => navigate('/triggers')}>
          ← {$t('trigger.title')}
        </button>
        <h1 class="text-2xl font-semibold">{$t('trigger.new')}</h1>
      </div>
    {:else}
      <div class="hidden items-center justify-between md:flex">
        <h1 class="text-2xl font-semibold">{$t('trigger.title')}</h1>
        <Button onclick={add}><Plus />{$t('trigger.new')}</Button>
      </div>
      <p class="mt-1 mb-6 text-muted-foreground">{$t('trigger.intro')}</p>
    {/if}
    {#if list.isPending && !creating}<LoadingRows trailing />
    {:else if list.error && !creating}<ErrorToast message={list.error} retry={() => list.refetch()} />
    {:else}
      {#if !creating && rows.length}
        <div class="mb-2 flex flex-wrap items-center justify-between gap-3">
          <h2 class="font-medium">{$t('trigger.configured')} ({rows.length})</h2>
          <div class="flex gap-1 rounded-action bg-muted p-1">
            {#each filters as f}<button
                class="rounded-action px-2 py-1 text-xs text-muted-foreground aria-pressed:bg-card aria-pressed:text-foreground aria-pressed:shadow-xs"
                aria-pressed={filter === f}
                onclick={() => (filter = f)}
              >
                {$t(`schedule.${f}`)}
                {filtered(f).length}
              </button>{/each}
          </div>
        </div>
        <Item.Group class="mb-7 gap-0">
          {#each filtered(filter) as row (row.trigger_id)}
            <TriggerRow apps={apps.data} {row} created={row.trigger_id === created} />
            <Item.Separator class="my-0 bg-foreground/6 dark:bg-foreground/7" />
          {:else}<p class="py-8 text-center text-muted-foreground">
              {$t(filter === 'enabled' ? 'trigger.emptyEnabled' : 'trigger.emptyDisabled')}
            </p>{/each}
        </Item.Group>
      {/if}
      <TriggerCatalog {rows} {creating} connected={!!apps.data?.some((a) => a.installation_count)} />
    {/if}
  {/if}
</section>
