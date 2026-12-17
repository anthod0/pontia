<script lang="ts">
  import './automation.css'
  import { goto } from '$app/navigation'
  import { dashboardPath } from '$lib/navigation'
  import { t } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { Button } from '$lib/components/ui/button'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import * as Tabs from '$lib/components/ui/tabs'
  import * as Empty from '$lib/components/ui/empty'
  import * as Collapse from '$lib/components/ui/collapsible'
  import CountedTabsList from '$lib/components/CountedTabsList.svelte'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import Plus from 'phosphor-svelte/lib/PlusIcon'
  import Automation from 'phosphor-svelte/lib/ArrowsClockwiseIcon'
  import Clock from 'phosphor-svelte/lib/ClockCountdownIcon'
  import Tree from 'phosphor-svelte/lib/TreeStructureIcon'
  import Lightning from 'phosphor-svelte/lib/LightningIcon'
  import WifiSlash from 'phosphor-svelte/lib/WifiSlashIcon'
  import Arrow from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import type { Bot } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { useDashboardHost } from '../../device/hostContext'
  import MobileBotSheet from '../../views/mobile/bots/MobileBotSheet.svelte'
  import MobileAction from '../triggers/MobileAction.svelte'
  import WorkflowPanel from '../workflows/WorkflowPanel.svelte'
  import type { WorkflowReference } from '../workflows/reference'
  import AutomationItem from './AutomationItem.svelte'
  import WorkflowItem from './WorkflowItem.svelte'
  import { automationLists, kinds, titles, type Kind } from './model.svelte'

  let {
    bot,
    topicId,
    topicTitle,
    mobile = false,
    focus = $bindable(null),
    selectedId = $bindable(null),
    ondraft,
    onquote,
    onopensession,
  }: {
    bot: Bot
    topicId: string | null
    topicTitle?: string
    mobile?: boolean
    focus?: string | null
    selectedId?: string | null
    ondraft: (text: string, hint: string) => void
    onquote: (workflow: WorkflowReference) => void
    onopensession: (id: string) => void
  } = $props()
  const device = useDeviceRuntime()
  const host = useDashboardHost()
  const online = $derived(host.activeDevice?.state === 'online')
  const stack = useMobileStack()
  const data = automationLists(
    () => bot.bot_id,
    () => topicId,
  )
  const { queries } = data
  const filter = $derived(kinds.find((k) => k === focus))
  const tabs = $derived([
    { value: 'all', label: $t('schedule.all') },
    ...kinds.map((value) => ({ value, label: $t(titles[value]) })),
  ])
  const place = $derived(topicId ? '# ' + (topicTitle ?? topicId) : $t('schedule.mainChat'))
  const target = $derived({ bot: bot.name, place })
  const scope = $derived($t('automation.scope', target))
  const empty = $derived(
    kinds.every((k) => queries[k].isSuccess && !data.sections[k].current.length && !data.sections[k].other.length) &&
      !data.finished.length,
  )
  const examples = $derived({
    schedules: $t('automation.scheduleExample'),
    triggers: 'GitHub, Stripe, Linear, Webhook, ' + $t('trigger.load') + '…',
    workflows: $t('automation.workflowExample'),
  })
  const icons = { schedules: Clock, triggers: Lightning, workflows: Tree }
  const labels = { schedules: 'automation.schedule', triggers: 'trigger.new', workflows: 'automation.workflow' } as const
  const issues = {
    schedules: 'automation.failed',
    triggers: 'automation.attention',
    workflows: 'automation.blocked',
  } as const
  let sheet = $state(false)
  let drafting = false
  let expanded = $derived({ schedules: filter === 'schedules', triggers: filter === 'triggers', workflows: false })
  let older = $state(false)
  function create(kind: Kind) {
    if (kind === 'triggers') {
      void goto(dashboardPath('/triggers/new'), {
        state: { triggerOrigin: { bot_id: bot.bot_id, topic_id: topicId ?? undefined }, mobileBack: mobile },
      })
    } else {
      ondraft(
        $t(kind === 'schedules' ? 'automation.scheduleDraft' : 'automation.workflowDraft'),
        $t(kind === 'schedules' ? 'automation.scheduleHint' : 'automation.workflowHint', target),
      )
    }
  }
  function open(id: string) {
    selectedId = id
  }
</script>

{#snippet choice(kind: Kind)}
  {@const Icon = icons[kind]}
  <Icon class="size-4 shrink-0" />
  <span class="text-left">
    {$t(labels[kind])}<span class="block text-xs text-muted-foreground">
      {kind === 'triggers' ? $t('automation.choose') : $t('automation.draft', { bot: bot.name })}
    </span>
  </span>
{/snippet}
{#snippet rows(kind: Kind, other: boolean)}
  {@const section = data.sections[kind]}
  {@const items = other
    ? kind === 'workflows' && older
      ? data.finished
      : section.other
    : filter
      ? section.current
      : section.current.slice(0, 3)}
  <div>
    {#each items as row ('workflow_id' in row ? row.workflow_id : 'schedule_id' in row ? row.schedule_id : row.trigger_id)}
      {#if 'workflow_id' in row}<WorkflowItem item={row} finished={other} {open} now={data.now} />
      {:else}<AutomationItem {row} {other} {open} {mobile} {online} now={data.now} botId={bot.bot_id} {topicId} />{/if}
    {/each}
  </div>
{/snippet}
{#snippet sectionList(kind: Kind)}
  {@const query = queries[kind]}
  {@const section = data.sections[kind]}
  {@const count = section.current.length}
  {@const finished = kind === 'workflows'}
  {@const other = section.other.length}
  {@const title = $t(titles[kind])}
  <section>
    {#if !filter}
      <h3 class="flex h-6.5 items-center gap-1 px-2 text-xs font-medium text-muted-foreground pointer-coarse:h-8">
        {title}
        {#if query.isSuccess || (!online && query.data)}{count}
          {#if section.attention}<span
              class={[
                'font-normal',
                finished ? 'text-interrupted' : kind === 'schedules' ? 'text-destructive' : 'text-warning',
              ]}
            >
              · {$t(issues[kind], { n: section.attention })}
            </span>{/if}
        {/if}
      </h3>
    {/if}
    {#if query.error && (online || !query.data)}
      <div role="alert" class="flex min-h-7 items-center justify-between gap-2 px-2 text-xs text-destructive">
        {$t('automation.load', { kind: title, error: query.error.message })}<button
          class="shrink-0 text-primary pointer-coarse:min-h-11"
          onclick={() => query.refetch()}
        >
          ↻ {$t('common.retry')}
        </button>
      </div>
    {:else if query.isPending}
      {#each [1, 2] as i}<div class="grid grid-cols-[16px_1fr] gap-2 px-2 py-3">
          <Skeleton class="row-span-2 size-4 rounded-full" /><Skeleton class="h-3 w-2/3" /><Skeleton class="h-2.5 w-1/2" />
        </div>{/each}
    {:else}
      {@render rows(kind, false)}
      {#if !count}
        <div class="line">
          {finished && data.finished.length ? $t('automation.noActive') : $t('automation.empty', { kind: title, place })}
          <button class="min-h-7 text-primary pointer-coarse:min-h-11" onclick={() => create(kind)}>
            {$t('automation.new')}
          </button>
        </div>
      {:else if !filter && count > 3}
        <button class="line pl-8.5! text-primary!" onclick={() => (focus = kind)}>
          {finished ? $t('automation.more', { n: count - 3 }) : $t('automation.showAll', { n: count })}<Caret />
        </button>
      {/if}
      {#if other || (finished && data.finished.length)}
        <Collapse.Root bind:open={() => expanded[kind], (value) => (expanded = { ...expanded, [kind]: value })}>
          <Collapse.Trigger class="line group">
            <Caret class="group-data-[state=open]:rotate-90" />
            {finished
              ? $t('automation.recent', { n: other })
              : $t(topicId ? 'automation.other' : 'automation.topics', { bot: bot.name, n: other })}
            {#if !expanded[kind] && section.otherAttention}<span class="text-warning">
                · {$t('automation.attention', { n: section.otherAttention })}
              </span>{/if}
          </Collapse.Trigger>
          <Collapse.Content>
            {@render rows(kind, true)}
            {#if finished && !older && data.finished.length > other}<button class="line" onclick={() => (older = true)}>
                {$t('workflows.showOlder')}
              </button>{/if}
          </Collapse.Content>
        </Collapse.Root>
      {/if}
      {#if filter && !finished}<a class="line text-primary!" href={dashboardPath('/' + kind)}>
          {$t('automation.manage', { kind: title })}<Arrow />
        </a>{/if}
    {/if}
  </section>
{/snippet}
{#if selectedId}
  <WorkflowPanel
    {device}
    items={queries.workflows.data}
    listLoading={queries.workflows.isPending}
    listError={queries.workflows.error}
    active
    bind:selectedId
    backLabel={$t('schedule.automation')}
    onretry={() => queries.workflows.refetch()}
    {onopensession}
    {onquote}
  />
{:else}
  <div class={['automations min-h-0 overflow-y-auto overscroll-contain', mobile ? 'pt-2' : 'px-2 py-3']}>
    {#if empty && online}
      <Empty.Root>
        <Empty.Header>
          <Empty.Media variant="icon" class="size-10"><Automation /></Empty.Media><Empty.Title>
            {$t('automation.emptyTitle', target)}
          </Empty.Title><Empty.Description>{$t('automation.emptyBody', target)}</Empty.Description>
        </Empty.Header>
      </Empty.Root>
      <div>
        {#each kinds as kind}
          {@const Icon = icons[kind]}
          <button class="automation-row items-center" onclick={() => create(kind)}>
            <Icon class="size-4" />
            <span class="font-medium text-heading">
              {$t(titles[kind])}
              <span class="automation-meta block font-normal text-muted-foreground">{examples[kind]}</span>
            </span>
            <span class="flex items-center gap-1 text-xs text-primary">
              {$t(kind === 'triggers' ? 'trigger.chooseSource' : 'automation.draftInChat')}<Caret />
            </span>
          </button>
        {/each}
      </div>
      <p class="p-3 text-xs text-muted-foreground">{$t('automation.emptyTarget', target)}</p>
    {:else}
      <Tabs.Root value={filter ?? 'all'} onValueChange={(value) => (focus = value === 'all' ? null : value)} class="gap-1.5">
        <div
          class={[
            'flex items-center justify-between gap-1',
            mobile
              ? '[&_[data-slot=tabs-list]]:w-full [&_[role=tab]]:flex-1! [&_[role=tab]]:px-0! [&_[role=tab]]:text-13'
              : 'px-1',
          ]}
        >
          <CountedTabsList label={$t('schedule.automation')} {tabs} />
          {#if mobile}
            <MobileAction label={$t('automation.new')} onclick={() => (filter ? create(filter) : (sheet = true))} />
            <MobileBotSheet bind:open={sheet} title={$t('automation.new')}>
              <p class="truncate text-13 text-muted-foreground">{scope}</p>
              {#each kinds as kind}<button class="mobile-row" onclick={() => stack?.back(() => create(kind))}>
                  {@render choice(kind)}
                </button>{/each}
            </MobileBotSheet>
          {:else if filter}
            <Button
              variant="ghost"
              size="sm"
              class="px-1"
              title={$t(labels[filter]) + ' · ' + scope}
              onclick={() => filter && create(filter)}
            >
              <Plus />{$t('automation.new')}
            </Button>
          {:else}
            <Menu.Root>
              <Menu.Trigger class="flex h-7 shrink-0 items-center gap-1 rounded-action px-1 text-13 hover:bg-muted">
                <Plus />{$t('automation.new')}
              </Menu.Trigger>
              <Menu.Content
                align="end"
                onCloseAutoFocus={(e) => {
                  if (drafting) e.preventDefault()
                  drafting = false
                }}
              >
                <Menu.Label class="max-w-72 truncate text-xs text-muted-foreground">{scope}</Menu.Label>
                {#each kinds as kind}<Menu.Item
                    onSelect={() => {
                      drafting = kind !== 'triggers'
                      create(kind)
                    }}
                  >
                    {@render choice(kind)}
                  </Menu.Item>{/each}
              </Menu.Content>
            </Menu.Root>
          {/if}
        </div>
        <p class="truncate px-2 text-xs text-muted-foreground" title={scope}>{scope}</p>
        {#if !online}<p class="flex items-center gap-1 px-2 text-xs text-muted-foreground">
            <WifiSlash class="shrink-0" />{$t('automation.offline')}
          </p>{/if}
        <Tabs.Content value={filter ?? 'all'} class="space-y-3.5">
          {#each kinds as kind (kind)}{#if !filter || filter === kind}{@render sectionList(kind)}{/if}{/each}
        </Tabs.Content>
      </Tabs.Root>
    {/if}
  </div>
{/if}
