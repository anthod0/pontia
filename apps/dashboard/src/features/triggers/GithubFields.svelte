<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import SearchableMultiSelect from '$lib/components/ui/overlay/SearchableMultiSelect.svelte'
  import Check from 'phosphor-svelte/lib/CheckIcon'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import * as Select from '$lib/components/ui/select'
  import { Input } from '$lib/components/ui/input'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { t } from '$lib/i18n'
  import { dashboardPath } from '$lib/navigation'
  import { useDeviceRuntime } from '../../device/context'
  import type { GithubApp, GithubConfig } from '../../api/triggers'
  import { githubApps } from './queries'
  import { triggerError } from './model'
  import GithubAppCard from './GithubAppCard.svelte'
  import { postManifest, eventActions, conclusions, scenarios, type githubReturn } from './github'
  let {
    config = $bindable(),
    cooldown = $bindable(),
    ready = $bindable(),
    returned,
    depart,
    onpreset,
  }: {
    config: GithubConfig
    cooldown: number
    ready: boolean
    returned?: ReturnType<typeof githubReturn>
    depart: (go: () => void) => void
    onpreset: (name: string) => void
  } = $props()
  const device = useDeviceRuntime()
  let busy = $state(untrack(() => !!returned?.callback))
  const apps = githubApps(device, () => !busy)
  const probe = createQuery(
    () => ({
      queryKey: [device.id, 'webhookReadiness'],
      queryFn: ({ signal }) => device.api.webhookReadiness(signal),
    }),
    () => device.queryClient,
  )
  const app = $derived(apps.data?.find((a) => a.app_record_id === config.app_id))
  const step = $derived(!app ? 1 : app.installation_count ? 3 : 2)
  const live = createQuery(
    () => {
      const id = app?.app_record_id ?? ''
      return {
        queryKey: [device.id, 'githubPermissions', id],
        enabled: false,
        retry: false,
        queryFn: async ({ signal }) => {
          const updated = await device.api.refreshGithub(id, signal)
          device.queryClient.setQueryData<GithubApp[]>([device.id, 'triggers', 'githubApps'], (items) =>
            items?.map((item) => (item.app_record_id === id ? updated : item)),
          )
          return updated
        },
      }
    },
    () => device.queryClient,
  )
  const subscribed = $derived(app?.subscribed_events)
  const choices = $derived([...new Set([...(subscribed ?? Object.keys(eventActions)), ...config.events])])
  let org = $state('')
  let error = $state('')
  let focus = $state(untrack(() => !!returned?.app))
  let eventsPanel = $state<HTMLFieldSetElement>()
  $effect(() => {
    if (!busy && !config.app_id && apps.data?.length) config.app_id = apps.data[0].app_record_id
    ready = !busy && !!app && (!!app.installation_count || live.isError)
    if (ready && focus && eventsPanel) {
      focus = false
      eventsPanel.focus()
    }
  })
  onMount(() => {
    if (returned?.callback) void complete(returned.callback)
    else if (returned?.app) {
      const id = returned.app
      config.app_id = id
      void apps.refetch().then(({ isSuccess }) => {
        if (isSuccess && app?.app_record_id === id && !app.installed_repos.length) void live.refetch()
      })
    }
  })
  async function complete(callback: { code: string; state: string }) {
    try {
      if (!callback.code || !callback.state) throw new Error($t('github.invalid'))
      const created = await device.api.completeGithub(callback)
      config.app_id = created.app_record_id
      await apps.refetch()
    } catch (e) {
      error = triggerError(e, $t)
    } finally {
      busy = false
    }
  }
  async function connect() {
    busy = true
    error = ''
    try {
      const base = location.origin + dashboardPath('/triggers/new')
      const session = await device.api.prepareGithub({
        redirect_url: base + '?github_callback=1',
        setup_url: base + '?github_installed=1',
        org: org.trim() || undefined,
      })
      depart(() => postManifest(session))
    } catch (e) {
      error = triggerError(e, $t)
    } finally {
      busy = false
    }
  }
  const filters = $derived(config.filters ?? {})
  function update(patch: GithubConfig['filters']) {
    config.filters = { ...filters, ...patch }
  }
  const workflow = $derived(config.events.includes('workflow_run'))
  const branching = $derived(
    config.events.some((e) =>
      ['push', 'pull_request', 'workflow_run', 'pull_request_review', 'release'].includes(e),
    ),
  )
  const actions = $derived([...new Set(config.events.flatMap((e) => eventActions[e] ?? []))])
  function select(events: string[], preset?: string) {
    const addWorkflow = !workflow && events.includes('workflow_run')
    config.events = events
    update({
      actions: preset ? [preset] : filters.actions?.filter((a) => actions.includes(a)),
      conclusions: workflow
        ? preset || addWorkflow
          ? ['failure', 'timed_out']
          : filters.conclusions
        : undefined,
      branches: branching ? filters.branches : undefined,
    })
  }
  function chooseAction(selected: string[]) {
    const incomplete = selected.some((a) => a === 'requested' || a === 'in_progress')
    update({ actions: selected, conclusions: incomplete ? undefined : filters.conclusions })
  }
  function chooseConclusion(selected: string[]) {
    const other = filters.actions?.filter((a) => !eventActions.workflow_run.includes(a)) ?? []
    update({ conclusions: selected, actions: selected.length ? [...other, 'completed'] : filters.actions })
  }
  const split = (text: string) => [
    ...new Set(
      text
        .split(/[,，]/)
        .map((v) => v.trim())
        .filter(Boolean),
    ),
  ]
</script>

{#snippet connectButton()}
  <p class="text-muted-foreground">{$t('github.explain')}</p>
  <details>
    <summary class="cursor-pointer text-primary">{$t('github.org')}</summary>
    <Input class="mt-2" aria-label={$t('github.org')} placeholder={$t('github.orgName')} bind:value={org} />
  </details>
  <Button disabled={busy || !probe.data?.remote_ready} class="h-auto min-h-9 justify-self-start whitespace-normal" onclick={connect}>
    {$t('github.connect')} ↗
  </Button>
{/snippet}
<div class="grid min-w-0 gap-3 rounded-item border bg-muted/30 p-3">
  {#if error || probe.error || apps.error}<p role="alert" class="text-destructive wrap-anywhere">
      {error || triggerError(probe.error ?? apps.error, $t)}
    </p>{/if}
  {#if probe.error || apps.error || probe.data?.remote_ready === false}
    {#if probe.data?.remote_ready === false}
      {@const command = 'pontia login && pontia remote enable'}
      <p class="text-warning-foreground">{$t('github.remote')}</p>
      <div class="flex flex-wrap items-center gap-2">
        <code class="select-all">{command}</code>
        <Button
          variant="outline"
          size="sm"
          onclick={async () => {
            try {
              await navigator.clipboard.writeText(command)
              toast.success($t('common.copied'))
            } catch {
              toast.error($t('github.manual'))
            }
          }}
        >
          {$t('common.copy')}
        </Button>
      </div>
    {/if}
    <Button
      class="justify-self-start"
      variant="outline"
      onclick={() => {
        void probe.refetch()
        void apps.refetch()
      }}
    >
      {$t('common.retry')}
    </Button>
  {:else if probe.data && !probe.data.edge_online}<p class="text-warning-foreground">
      {$t('github.offline')}
    </p>{/if}
  {#if busy || apps.isPending}<p role="status">{$t('github.loading')}</p>
  {:else}
    <ol class="grid min-w-0 gap-1" aria-label={$t('github.setup')}>
      {#each [$t('github.createApp'), $t('github.installApp'), $t('github.configure')] as title, index}
        {@const number = index + 1}
        {@const active = step === number}
        <li aria-current={active ? 'step' : undefined}
          class={['grid min-w-0 grid-cols-[auto_1fr] items-center gap-x-2 rounded-item p-2',
            active ? 'bg-card ring-1 ring-primary/40' : 'text-muted-foreground']}>
          <span class={['grid size-6 place-items-center rounded-full text-xs font-semibold',
            active ? 'bg-primary text-primary-foreground' : number < step ? 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-400' : 'border']}>
            {#if number < step}
              <Check weight="bold" aria-hidden="true" />
              <span class="sr-only">{$t('github.done')}</span>
            {:else}{number}{/if}
          </span>
          <h3 class="min-w-0 font-medium">{title}</h3>
          {#if active}
            <div class="col-span-2 mt-2 grid min-w-0 gap-2 sm:pl-8">
              {#if app}
                <p class="text-muted-foreground">{$t(step === 2 ? 'github.installExplain' : 'github.connected')}</p>
                {#key app.app_record_id}<GithubAppCard
                    {app}
                    removed={() => (config.app_id = '')}
                    install={() => depart(() => location.assign(app.install_url))}
                  />{/key}
                <div class="flex flex-wrap items-center gap-2">
                  <Button size="sm" variant="outline" disabled={live.isFetching} onclick={() => void live.refetch()}>
                    {$t('common.refresh')}
                  </Button>
                  {#if live.isFetching}<span role="status">{$t('github.refreshing')}</span>{/if}
                </div>
                {#if live.isError}<p class="text-warning-foreground" role="status">{$t('github.refreshFailed')}</p>{/if}
                {#if subscribed}
                  <p class="text-muted-foreground wrap-anywhere">
                    {$t('github.subscribed', { events: subscribed.join(', ') || '—' })}
                  </p>
                {/if}

                {#if step === 3}
                  <Button class="justify-self-start" onclick={() => {
                    eventsPanel?.focus()
                    eventsPanel?.scrollIntoView({ block: 'start' })
                  }}>{$t('github.chooseEvents')} ↓</Button>
                {/if}
              {:else}
                {#if config.app_id}<p>{$t('github.missing')}</p>{/if}
                {@render connectButton()}
              {/if}
            </div>
          {:else if number === 2 && step === 1}
            <p class="col-start-2 text-sm">{$t('github.installExplain')}</p>
          {/if}
        </li>
      {/each}
    </ol>
    {#if apps.data?.length}
      <details open={!app}>
        <summary class="cursor-pointer text-primary">{$t('github.switch')}</summary>
        <div class="mt-2 grid min-w-0 gap-2">
          <ResponsiveSelect
            label={$t('github.switchApp')}
            options={apps.data}
            keyOf={(item) => item.app_record_id}
            labelOf={(item) => item.name}
            bind:value={config.app_id}
            triggerClass="w-full min-w-0"
            side="bottom"
          >
            {#snippet trigger()}<span class="truncate">{app?.name ?? $t('github.switchApp')}</span>{/snippet}
            {#snippet option(item)}<span class="wrap-anywhere">{item.name}</span>{/snippet}
          </ResponsiveSelect>
          {#if app}{@render connectButton()}{/if}
        </div>
      </details>
    {/if}
  {/if}
</div>
<fieldset class="grid min-w-0 gap-3" bind:this={eventsPanel} tabindex="-1">
  <legend class="mb-2 font-medium">{$t('github.scenarios')}</legend>
  <div class="flex flex-wrap gap-2">
    {#each Object.keys(scenarios).filter((key) => !subscribed || subscribed.includes(key)) as key}
      {@const event = key as keyof typeof scenarios}
      <Button
        size="sm"
        variant="outline"
        onclick={() => {
          select([event], scenarios[event])
          onpreset($t(`github.${event}`))
        }}
      >
        {$t(`github.${event}`)}
      </Button>
    {/each}
  </div>
  <SearchableMultiSelect
    label={$t('github.events')}
    placeholder={$t('github.selectEvents')}
    items={choices}
    bind:value={() => config.events, select}
  />
  {#snippet list(key: 'branches' | 'labels')}
    <label class="grid min-w-0 gap-1.5">
      {$t(`github.${key}`)}
      <Input
        placeholder={$t('github.listHint')}
        value={filters[key]?.join(', ') ?? ''}
        onchange={(e) => update({ [key]: split(e.currentTarget.value) })}
      />
    </label>
  {/snippet}
  {#if app?.installed_repos.length || filters.repos?.length}
    <SearchableMultiSelect
      label={$t('github.repos')}
      placeholder={$t('github.any')}
      items={app?.installed_repos ?? []}
      bind:value={() => filters.repos ?? [], (repos) => update({ repos })}
    />
  {/if}
  {#if app && !app.installed_repos.length}
    <p class="text-muted-foreground">{$t('github.noRepos')}</p>
  {/if}
  {#if workflow}
    <div class="grid min-w-0 gap-1.5">
      <span class="font-medium">{$t('github.results')}</span>
      <Select.Root type="multiple" bind:value={() => filters.conclusions ?? [], chooseConclusion}>
        <Select.Trigger class="w-full min-w-0 pointer-coarse:data-[size=default]:h-11" aria-label={$t('github.results')}>
          <span class="truncate">{filters.conclusions?.join(', ') || $t('github.any')}</span>
          {#if filters.conclusions && filters.conclusions.length > 1}
            <span class="ml-auto text-muted-foreground tabular-nums">{filters.conclusions.length}</span>
          {/if}
        </Select.Trigger>
        <Select.Content
          side="bottom"
          class="w-(--bits-select-anchor-width) max-h-[min(12rem,var(--bits-select-content-available-height))]"
        >
          {#each conclusions as item (item)}
            <Select.Item value={item} label={item} class="break-all">{item}</Select.Item>
          {/each}
        </Select.Content>
      </Select.Root>
    </div>
  {/if}
  {#if branching}{@render list('branches')}{/if}
  {#if actions.length}
    <SearchableMultiSelect
      label={$t('github.actions')}
      placeholder={$t('github.any')}
      items={actions}
      bind:value={() => filters.actions ?? [], chooseAction}
    />
  {/if}
  <details>
    <summary class="cursor-pointer font-medium">{$t('trigger.more')}</summary>
    <div class="mt-3 grid gap-3">
      {@render list('labels')}
      <label class="flex items-center gap-2">
        <Checkbox
          checked={filters.ignore_bots ?? !(workflow && config.events.length === 1)}
          onCheckedChange={(v) => update({ ignore_bots: v })}
        />{$t('github.bots')}
      </label>
      <label class="flex items-center gap-2">
        <Checkbox
          checked={filters.ignore_drafts ?? true}
          onCheckedChange={(v) => update({ ignore_drafts: v })}
        />{$t('github.drafts')}
      </label>
      <label class="grid gap-1">
        {$t('github.cooldown')}<Input type="number" min="0" bind:value={cooldown} />
      </label>
    </div>
  </details>
</fieldset>
