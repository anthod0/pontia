<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import SearchableMultiSelect from '$lib/components/ui/overlay/SearchableMultiSelect.svelte'
  import Github from 'phosphor-svelte/lib/GithubLogoIcon'
  import Plus from 'phosphor-svelte/lib/PlusIcon'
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
    ondefault,
    eventsHeading,
  }: {
    config: GithubConfig
    cooldown: number
    ready: boolean
    returned?: ReturnType<typeof githubReturn>
    depart: (go: () => void) => void
    eventsHeading: import('svelte').Snippet
    ondefault: (id: string) => void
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
  const manageRepos = (url: string) => depart(() => location.assign(url))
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
  let connecting = $state(false)
  let organization = $state(false)
  const manualOption = ':manual'
  let selectedOrg = $state('')
  let manualOrg = $state('')
  const orgs = createQuery(
    () => ({
      queryKey: [device.id, 'githubOrgs'],
      enabled: organization && (!app || connecting),
      retry: false,
      refetchOnWindowFocus: false,
      queryFn: ({ signal }) => device.api.githubOrgs(signal),
    }),
    () => device.queryClient,
  )
  const manual = $derived(!orgs.data?.length || selectedOrg === manualOption)
  const org = $derived(manual ? manualOrg.trim() : selectedOrg)
  let error = $state('')
  let focus = $state(untrack(() => !!returned?.app))
  let eventsPanel = $state<HTMLFieldSetElement>()
  $effect(() => {
    if (!busy && !config.app_id && apps.data?.length) {
      config.app_id = (apps.data.find((a) => a.installation_count) ?? apps.data[0]).app_record_id
      ondefault(config.app_id)
    }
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
        org: organization ? org : undefined,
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
  const ignoreBots = $derived(filters.ignore_bots ?? !(workflow && config.events.length === 1))
  const ignoreDrafts = $derived(filters.ignore_drafts ?? true)
  const settings = $derived(
    [
      ignoreBots && $t('github.bots'),
      ignoreDrafts && $t('github.drafts'),
      $t('trigger.cooldown') + ' ' + $t('trigger.seconds', { n: cooldown }),
    ]
      .filter(Boolean)
      .join(' · '),
  )
  const failureConclusions = ['failure', 'timed_out']
  function select(events: string[], preset?: keyof typeof scenarios) {
    const addWorkflow = !workflow && events.includes('workflow_run')
    config.events = events
    update({
      actions: preset
        ? [...new Set([...(filters.actions ?? []), scenarios[preset]])]
        : filters.actions?.filter((a) => actions.includes(a)),
      conclusions: workflow
        ? preset === 'workflow_run' || addWorkflow
          ? [...failureConclusions]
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
  <div class="flex flex-wrap gap-2">
    {#each [false, true] as isOrg}
      {@const active = organization === isOrg}
      <Button
        variant="outline"
        aria-pressed={active}
        class={active ? 'border-primary bg-selected text-primary' : ''}
        onclick={() => (organization = isOrg)}
      >
        {#if active}<Check weight="bold" aria-hidden="true" />{/if}
        {isOrg ? $t('github.org') : $t('github.personal')}
      </Button>
    {/each}
  </div>
  {#if organization}
    {#if orgs.data?.length}
      <ResponsiveSelect
        label={$t('github.orgName')}
        options={[...orgs.data, null]}
        keyOf={(item) => item?.login ?? manualOption}
        labelOf={(item) => item?.login ?? $t('github.otherOrg')}
        bind:value={selectedOrg}
        triggerClass="w-full min-w-0 bg-background"
        side="bottom"
      >
        {#snippet trigger()}
          <span class="truncate">{manual ? $t('github.otherOrg') : selectedOrg || $t('github.selectOrg')}</span>
        {/snippet}
        {#snippet option(item)}
          {item?.login ?? $t('github.otherOrg')}
        {/snippet}
      </ResponsiveSelect>
    {/if}
    {#if manual}
      <Input
        aria-label={$t('github.orgName')}
        placeholder={$t('github.orgName')}
        bind:value={manualOrg}
        oninput={() => (selectedOrg = manualOption)}
      />
    {/if}
  {/if}
  <Button
    disabled={busy || !probe.data?.remote_ready || (organization && !org)}
    class="h-auto min-h-9 justify-self-start whitespace-normal"
    onclick={connect}
  >
    {$t('github.connect')} ↗
  </Button>
{/snippet}
<div class="grid min-w-0 gap-3">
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
    <ol class="min-w-0" aria-label={$t('github.setup')}>
      {#each [$t('github.createApp'), $t('github.installApp'), $t('github.configure')] as title, index}
        {@const number = index + 1}
        {@const active = step === number}
        <li
          aria-current={active ? 'step' : undefined}
          class="relative grid grid-cols-[22px_minmax(0,1fr)] gap-x-3 not-last:pb-5"
        >
          {#if number < 3}<span class="absolute top-[26px] bottom-1 left-[10px] border-l"></span>{/if}
          <span
            class={[
              'grid size-[22px] place-items-center rounded-full text-xs font-semibold',
              active
                ? 'bg-primary-solid text-primary-foreground'
                : number < step
                  ? 'bg-success/16 text-success'
                  : 'border text-muted-foreground',
            ]}
          >
            {#if number < step}
              <Check weight="bold" aria-hidden="true" />
              <span class="sr-only">{$t('github.done')}</span>
            {:else}{number}{/if}
          </span>
          <h3
            class={[
              'leading-[22px] wrap-anywhere',
              active ? 'font-medium text-heading' : 'text-muted-foreground',
            ]}
          >
            {title}
            {#if number < step && app}
              · {number === 1 ? app.name : $t('github.installed', { n: app.installed_repos.length })}{/if}
          </h3>
          {#if active}
            <div class="col-start-2 mt-3 grid min-w-0 gap-3">
              {#if step === 2}<p class="text-13 text-muted-foreground">{$t('github.installExplain')}</p>{/if}
              {#if config.app_id && !app}<p>{$t('github.missing')}</p>{/if}
              {#if apps.data?.length}
                <div class="flex flex-wrap items-center gap-2">
                  <ResponsiveSelect
                    label={$t('github.switchApp')}
                    options={[...apps.data, null]}
                    keyOf={(item) => item?.app_record_id ?? 'connect'}
                    labelOf={(item) => item?.name ?? $t('github.connectAnother')}
                    bind:value={
                      () => config.app_id,
                      (id) => {
                        connecting = id === 'connect'
                        if (!connecting) config.app_id = id
                      }
                    }
                    triggerClass="min-w-0 max-w-full bg-background"
                    side="bottom"
                  >
                    {#snippet trigger()}
                      <Github />
                      {#if app}<span
                          class={[
                            'size-2 shrink-0 rounded-full',
                            app.installation_count ? 'bg-emerald-500' : 'bg-warning',
                          ]}
                        ></span>{/if}
                      <strong class="truncate">{app?.name ?? $t('github.switchApp')}</strong>
                    {/snippet}
                    {#snippet option(item)}
                      {#if item}<span class="wrap-anywhere">{item.name}</span>
                      {:else}<span class="flex w-full items-center gap-2 border-t pt-2 text-primary">
                          <Plus />{$t('github.connectAnother')}
                        </span>{/if}
                    {/snippet}
                  </ResponsiveSelect>
                  {#if app}
                    {#if !app.installation_count}
                      <span class="text-13 text-muted-foreground">{$t('github.pending')}</span>
                    {/if}
                    <Button
                      class="ml-auto"
                      size="sm"
                      variant="ghost"
                      disabled={live.isFetching}
                      onclick={() => void live.refetch()}
                    >
                      {$t('common.refresh')}
                    </Button>
                    {#key app.app_record_id}
                      <GithubAppCard {app} {manageRepos} removed={() => (config.app_id = '')} />
                    {/key}
                  {/if}
                </div>
              {/if}
              {#if !app}{@render connectButton()}
              {:else}
                {#if connecting}
                  <div class="grid gap-2 border-l-2 pl-3.5">
                    {@render connectButton()}
                    <Button class="justify-self-start" variant="ghost" onclick={() => (connecting = false)}>
                      {$t('common.cancel')}
                    </Button>
                  </div>
                {/if}
                {#if live.isFetching}<span role="status">{$t('github.refreshing')}</span>{/if}
                {#if live.isError}<p class="text-warning-foreground" role="status">
                    {$t('github.refreshFailed')}
                  </p>{/if}
                {#if subscribed}<p class="text-13 text-muted-foreground wrap-anywhere">
                    {$t('github.subscribed', { events: subscribed.join(', ') || '—' })}
                  </p>{/if}
                {#if step === 2}<Button
                    class="h-auto min-h-9 justify-self-start whitespace-normal"
                    onclick={() => manageRepos(app.install_url)}
                  >
                    {$t('github.install')} ↗
                  </Button>{/if}
              {/if}
            </div>
          {:else if number === 2 && step === 1}
            <p class="col-start-2 text-13 text-muted-foreground">{$t('github.installExplain')}</p>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
</div>
{#if ready}
  {@render eventsHeading()}

  <fieldset class="mt-1 grid min-w-0 gap-[18px] outline-none" bind:this={eventsPanel} tabindex="-1">
    <legend class="mb-2 font-medium text-heading">{$t('trigger.presets')}</legend>
    <div class="flex flex-wrap gap-2">
      {#each Object.keys(scenarios).filter((key) => !subscribed || subscribed.includes(key)) as key}
        {@const event = key as keyof typeof scenarios}
        {@const selected =
          config.events.includes(event) &&
          filters.actions?.includes(scenarios[event]) &&
          (event !== 'workflow_run' ||
            (filters.conclusions?.length === failureConclusions.length &&
              failureConclusions.every((value) => filters.conclusions?.includes(value))))}
        <Button
          aria-pressed={!!selected}
          class={selected ? 'border-primary bg-selected text-primary' : ''}
          size="sm"
          variant="outline"
          onclick={() => {
            if (selected) select(config.events.filter((e) => e !== event))
            else select([...new Set([...config.events, event])], event)
            onpreset(
              config.events
                .filter((e) => Object.hasOwn(scenarios, e))
                .map((e) => $t(`github.${e as keyof typeof scenarios}`))
                .join(' · '),
            )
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
        <span class="font-medium text-heading">
          {$t(`github.${key}`)}
          <small class="font-normal text-muted-foreground">{$t('trigger.optional')}</small>
        </span>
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
        optional={$t('trigger.optional')}
        placeholder={$t('github.any')}
        items={app?.installed_repos ?? []}
        bind:value={() => filters.repos ?? [], (repos) => update({ repos })}
      />
    {/if}
    {#if app && !app.installed_repos.length}
      <p class="text-muted-foreground">{$t('github.noRepos')}
        {#if app.installation_count}
          <Button variant="link" class="h-auto p-0" onclick={() => manageRepos(app.install_url)}>
            {$t('github.manageRepos')} ↗
          </Button>
        {/if}
      </p>
    {/if}
    {#if branching}<div class={['grid min-w-0 gap-[18px]', workflow && 'sm:grid-cols-2']}>
        {#if workflow}
          <div class="grid min-w-0 gap-1.5">
            <span class="font-medium text-heading">{$t('github.results')}</span>
            <Select.Root type="multiple" bind:value={() => filters.conclusions ?? [], chooseConclusion}>
              <Select.Trigger
                class="w-full min-w-0 pointer-coarse:data-[size=default]:h-11"
                aria-label={$t('github.results')}
              >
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
        {@render list('branches')}
      </div>{/if}
    {#if actions.length}
      <SearchableMultiSelect
        label={$t('github.actions')}
        optional={$t('trigger.optional')}
        placeholder={$t('github.any')}
        items={actions}
        bind:value={() => filters.actions ?? [], chooseAction}
      />
    {/if}
    <details>
      <summary class="cursor-pointer font-medium">
        {$t('trigger.more')}
        <span class="ml-2 text-xs font-normal text-muted-foreground sm:float-right">{settings}</span>
      </summary>
      <div class="mt-3 grid gap-3">
        {@render list('labels')}
        <label class="flex items-center gap-2">
          <Checkbox checked={ignoreBots} onCheckedChange={(v) => update({ ignore_bots: v })} />{$t(
            'github.bots',
          )}
        </label>
        <label class="flex items-center gap-2">
          <Checkbox checked={ignoreDrafts} onCheckedChange={(v) => update({ ignore_drafts: v })} />{$t(
            'github.drafts',
          )}
        </label>
        <label class="grid gap-1">
          {$t('trigger.cooldownSeconds')}<Input type="number" min="0" bind:value={cooldown} />
        </label>
      </div>
    </details>
  </fieldset>
{/if}
